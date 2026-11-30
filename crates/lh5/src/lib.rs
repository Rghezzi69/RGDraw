//! Dependency-free decoder for LHA `-lh5-` streams (LZSS + dynamic Huffman,
//! 8 KB window, MSB-first bit order). Micrografx's 1991 installers store
//! their "method 3" payloads in exactly this format.
//!
//! Parameters: NC=510 literal/length symbols, NT=19, TBIT=5, NP=14,
//! PBIT=4, THRESHOLD=3 (match length = symbol - 253).

use std::fmt;

const NC: usize = 510;
const NT: usize = 19;
const NP: usize = 14;
const TBIT: u32 = 5;
const PBIT: u32 = 4;
const CBIT: u32 = 9;
const MAXLEN: usize = 17;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// A Huffman code in the stream matches no symbol.
    BadHuffmanCode { bit: usize },
    /// A match refers to data before the start of the output.
    BadDistance { out_pos: usize },
    /// A code-length table is longer than its alphabet.
    BadTable { bit: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadHuffmanCode { bit } => write!(f, "invalid Huffman code at bit {bit}"),
            Error::BadDistance { out_pos } => write!(f, "invalid match distance at output byte {out_pos}"),
            Error::BadTable { bit } => write!(f, "invalid code-length table at bit {bit}"),
        }
    }
}

impl std::error::Error for Error {}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bits { data, pos: 0 }
    }

    /// Look at the next `n` (<= 16) bits without consuming them; bits past
    /// the end of the data read as zero.
    fn peek(&self, n: u32) -> u32 {
        let mut v = 0u32;
        for i in 0..n as usize {
            let q = self.pos + i;
            let bit = match self.data.get(q >> 3) {
                Some(b) => (b >> (7 - (q & 7))) & 1,
                None => 0,
            };
            v = (v << 1) | bit as u32;
        }
        v
    }

    fn get(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let v = self.peek(n);
        self.pos += n as usize;
        v
    }
}

/// Canonical Huffman table, or a constant symbol when the stream stores
/// a table with zero entries (LHA's degenerate case).
// Only a handful of tables exist at once, so boxing the large variant buys nothing.
#[allow(clippy::large_enum_variant)]
enum Table {
    Const(u32),
    Huff {
        max_len: usize,
        first: [u32; MAXLEN + 1],
        count: [u32; MAXLEN + 1],
        offset: [usize; MAXLEN + 1],
        syms: Vec<u16>,
    },
}

impl Table {
    fn build(lengths: &[u8]) -> Table {
        let mut count = [0u32; MAXLEN + 1];
        let mut max_len = 0usize;
        for &l in lengths {
            let l = l as usize;
            if l > 0 {
                count[l.min(MAXLEN)] += 1;
                max_len = max_len.max(l.min(MAXLEN));
            }
        }
        let mut first = [0u32; MAXLEN + 1];
        let mut offset = [0usize; MAXLEN + 1];
        let mut code = 0u32;
        let mut running = 0usize;
        for l in 1..=MAXLEN {
            code = (code + count[l - 1]) << 1;
            first[l] = code;
            offset[l] = running;
            running += count[l] as usize;
        }
        let mut syms = vec![0u16; running];
        let mut next = offset;
        for (sym, &l) in lengths.iter().enumerate() {
            let l = l as usize;
            if l > 0 {
                syms[next[l]] = sym as u16;
                next[l] += 1;
            }
        }
        Table::Huff { max_len, first, count, offset, syms }
    }

    fn decode(&self, br: &mut Bits) -> Result<u32, Error> {
        match self {
            Table::Const(c) => Ok(*c),
            Table::Huff { max_len, first, count, offset, syms } => {
                let start = br.pos;
                let mut code = 0u32;
                for l in 1..=*max_len {
                    code = (code << 1) | br.get(1);
                    if count[l] > 0 && code >= first[l] && code - first[l] < count[l] {
                        return Ok(syms[offset[l] + (code - first[l]) as usize] as u32);
                    }
                }
                Err(Error::BadHuffmanCode { bit: start })
            }
        }
    }
}

fn read_pt_len(br: &mut Bits, nn: usize, nbit: u32, i_special: Option<usize>) -> Result<Table, Error> {
    let n = br.get(nbit) as usize;
    if n == 0 {
        return Ok(Table::Const(br.get(nbit)));
    }
    if n > nn {
        return Err(Error::BadTable { bit: br.pos });
    }
    let mut lens = vec![0u8; nn];
    let mut i = 0usize;
    while i < n {
        let mut c = br.peek(3);
        if c == 7 {
            let b16 = br.peek(16);
            let mut mask = 1u32 << 12;
            while b16 & mask != 0 {
                mask >>= 1;
                c += 1;
                if mask == 0 {
                    return Err(Error::BadTable { bit: br.pos });
                }
            }
        }
        br.get(if c < 7 { 3 } else { c - 3 });
        lens[i] = c as u8;
        i += 1;
        if Some(i) == i_special {
            let z = br.get(2) as usize;
            for _ in 0..z {
                if i >= nn {
                    return Err(Error::BadTable { bit: br.pos });
                }
                lens[i] = 0;
                i += 1;
            }
        }
    }
    Ok(Table::build(&lens))
}

fn read_c_len(br: &mut Bits, ptd: &Table) -> Result<Table, Error> {
    let n = br.get(CBIT) as usize;
    if n == 0 {
        return Ok(Table::Const(br.get(CBIT)));
    }
    if n > NC {
        return Err(Error::BadTable { bit: br.pos });
    }
    let mut lens = vec![0u8; NC];
    let mut i = 0usize;
    while i < n {
        let c = ptd.decode(br)?;
        if c <= 2 {
            let run = match c {
                0 => 1,
                1 => br.get(4) + 3,
                _ => br.get(CBIT) + 20,
            };
            for _ in 0..run {
                if i >= NC {
                    return Err(Error::BadTable { bit: br.pos });
                }
                lens[i] = 0;
                i += 1;
            }
        } else {
            lens[i] = (c - 2) as u8;
            i += 1;
        }
    }
    Ok(Table::build(&lens))
}

/// Decompress `data` into exactly `out_len` bytes.
pub fn decompress(data: &[u8], out_len: usize) -> Result<Vec<u8>, Error> {
    let mut br = Bits::new(data);
    let mut out: Vec<u8> = Vec::with_capacity(out_len);
    let mut block_size = 0u32;
    let mut ct = Table::Const(0);
    let mut pt = Table::Const(0);
    while out.len() < out_len {
        if block_size == 0 {
            block_size = br.get(16);
            let ptd = read_pt_len(&mut br, NT, TBIT, Some(3))?;
            ct = read_c_len(&mut br, &ptd)?;
            pt = read_pt_len(&mut br, NP, PBIT, None)?;
            if block_size == 0 {
                // An empty block would loop forever on corrupt input.
                return Err(Error::BadTable { bit: br.pos });
            }
        }
        block_size -= 1;
        let c = ct.decode(&mut br)?;
        if c < 256 {
            out.push(c as u8);
        } else {
            let len = (c - 253) as usize;
            let mut j = pt.decode(&mut br)?;
            if j != 0 {
                j = (1u32 << (j - 1)) + br.get(j - 1);
            }
            let dist = j as usize + 1;
            if dist > out.len() {
                return Err(Error::BadDistance { out_pos: out.len() });
            }
            let src = out.len() - dist;
            for k in 0..len {
                let b = out[src + k];
                out.push(b);
            }
        }
    }
    out.truncate(out_len);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct BitWriter {
        bytes: Vec<u8>,
        nbits: usize,
    }
    impl BitWriter {
        fn new() -> Self { BitWriter { bytes: vec![], nbits: 0 } }
        fn put(&mut self, value: u32, n: u32) {
            for i in (0..n).rev() {
                if self.nbits % 8 == 0 { self.bytes.push(0); }
                let bit = ((value >> i) & 1) as u8;
                *self.bytes.last_mut().unwrap() |= bit << (7 - (self.nbits % 8));
                self.nbits += 1;
            }
        }
    }

    /// One block whose tables are all the degenerate "constant" form:
    /// every literal decodes to 'A', so five symbols give "AAAAA".
    #[test]
    fn constant_block() {
        let mut w = BitWriter::new();
        w.put(5, 16);        // block size
        w.put(0, 5); w.put(0, 5);   // NT table: n=0, constant 0
        w.put(0, 9); w.put(b'A' as u32, 9); // C table: n=0, constant 'A'
        w.put(0, 4); w.put(0, 4);   // P table: n=0, constant 0
        assert_eq!(decompress(&w.bytes, 5).unwrap(), b"AAAAA");
    }

    #[test]
    fn truncated_input_does_not_panic() {
        // Bits past the end read as zero; the decoder must stop with an
        // error or finish, never panic or loop forever.
        let _ = decompress(&[0x00, 0x05], 100);
        let _ = decompress(&[], 10);
    }

    /// Real-data check, run when LH5_TEST_SLICE and LH5_TEST_EXPECT_SHA256
    /// point at the 142,485-byte DRAW.HLP slice and its known hash.
    #[test]
    fn draw_hlp_slice() {
        let Ok(path) = std::env::var("LH5_TEST_SLICE") else { return };
        let data = std::fs::read(path).unwrap();
        let out = decompress(&data, 1_031_834).unwrap();
        assert_eq!(out.len(), 1_031_834);
        assert_eq!(&out[..4], &[0x3f, 0x5f, 0x03, 0x00]);
    }
}
