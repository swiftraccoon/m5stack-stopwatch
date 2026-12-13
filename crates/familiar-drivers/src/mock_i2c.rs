//! Register bus for the expander and PMIC tests.

use std::vec::Vec;

use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, Operation};

pub(crate) struct MockI2c {
    address: u8,
    pub(crate) writes: Vec<(u8, Vec<u8>)>,
    pub(crate) reads: Vec<(u8, Vec<u8>)>,
    pub(crate) echo_writes: bool,
    /// Keep returning the old value for this many reads of the next write.
    pub(crate) stale_reads: usize,
    pending: Option<(u8, Vec<u8>)>,
    pub(crate) transactions: usize,
    pub(crate) fail_at: Option<usize>,
}

impl MockI2c {
    pub(crate) fn new(address: u8) -> Self {
        Self {
            address,
            writes: Vec::new(),
            reads: Vec::new(),
            echo_writes: true,
            stale_reads: 0,
            pending: None,
            transactions: 0,
            fail_at: None,
        }
    }
}

impl ErrorType for MockI2c {
    type Error = ErrorKind;
}

impl I2c for MockI2c {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        assert_eq!(address, self.address);
        self.transactions += 1;
        if self.fail_at == Some(self.transactions) {
            return Err(ErrorKind::Bus);
        }

        match operations {
            [Operation::Write([register]), Operation::Read(buffer)] => {
                if let Some((reg, data)) = self.pending.take() {
                    if reg != *register {
                        self.pending = Some((reg, data));
                    } else if self.stale_reads > 0 {
                        self.stale_reads -= 1;
                        self.pending = Some((reg, data));
                    } else {
                        self.reads.insert(0, (reg, data));
                    }
                }
                buffer.fill(0);
                if let Some((_, data)) = self.reads.iter().find(|(reg, _)| reg == register) {
                    let len = buffer.len().min(data.len());
                    buffer[..len].copy_from_slice(&data[..len]);
                }
            }
            [Operation::Write(bytes)] => {
                self.writes.push((address, bytes.to_vec()));
                if self.echo_writes {
                    let change = (bytes[0], bytes[1..].to_vec());
                    if self.stale_reads > 0 {
                        self.pending = Some(change);
                    } else {
                        self.reads.insert(0, change);
                    }
                }
            }
            _ => panic!("expected a register read or write"),
        }
        Ok(())
    }
}
