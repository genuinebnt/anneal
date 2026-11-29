//! The float codecs. They share one trait, so a chunk can hold any of them, and one `Codec` id, which is the byte the
//! chunk header stores.

use crate::bits::{BitReader, BitWriter};

mod chimp; // Chimp and Chimp128: rounded leading zeros, and a 128-value history
mod elf; // erase the mantissa bits a short decimal does not need, then XOR
mod gorilla; // the XOR scheme of the Gorilla paper

use chimp::{Chimp, Chimp128};
pub(crate) use elf::{ElfXor, elf_erase};
use gorilla::GorillaXor;

pub(crate) trait ValueCodec {
    fn put(&mut self, w: &mut BitWriter, v: f64);
    fn get(&mut self, r: &mut BitReader) -> Option<f64>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Codec {
    Gorilla = 0,
    Chimp = 1,
    Chimp128 = 2,
    Elf = 3,
}
pub(crate) const CODECS: [Codec; 4] = [Codec::Gorilla, Codec::Chimp, Codec::Chimp128, Codec::Elf];
impl Codec {
    pub(crate) fn make(self) -> Box<dyn ValueCodec> {
        match self {
            Codec::Gorilla => Box::<GorillaXor>::default(),
            Codec::Chimp => Box::<Chimp>::default(),
            Codec::Chimp128 => Box::<Chimp128>::default(),
            Codec::Elf => Box::<ElfXor>::default(),
        }
    }
    pub(crate) fn from_id(id: u8) -> Option<Codec> {
        CODECS.get(id as usize).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits::BitReader;

    #[test]
    fn codec_ids_are_their_position_in_codecs() {
        for (i, c) in CODECS.iter().enumerate() {
            assert_eq!(Codec::from_id(i as u8), Some(*c));
            assert_eq!(*c as usize, i);
        }
        assert_eq!(Codec::from_id(4), None);
    }

    #[test]
    fn every_codec_keeps_nan_payloads_and_the_sign_of_zero() {
        let vals = [
            f64::from_bits(0x7ff8_0000_0000_0001),
            -0.0,
            0.0,
            f64::NEG_INFINITY,
        ];
        for codec in CODECS {
            let (mut w, mut c) = (BitWriter::default(), codec.make());
            vals.iter().for_each(|&v| c.put(&mut w, v));
            let (mut r, mut c) = (BitReader::new(&w.buf), codec.make());
            for v in vals {
                assert_eq!(c.get(&mut r).unwrap().to_bits(), v.to_bits(), "{codec:?}");
            }
        }
    }
}
