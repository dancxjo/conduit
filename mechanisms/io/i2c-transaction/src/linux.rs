//! Linux i2c-dev realization of the shared finite I²C provider contract.
use crate::{I2cDisposition, I2cProvider, I2cTransaction};
use std::{
    fs::File,
    io,
    os::{fd::AsRawFd, unix::fs::FileTypeExt},
};

const I2C_FUNCS: libc::c_ulong = 0x0705;
const I2C_RDWR: libc::c_ulong = 0x0707;
const I2C_FUNC_I2C: libc::c_ulong = 1;
const I2C_M_RD: u16 = 1;

#[repr(C)]
struct Message {
    address: u16,
    flags: u16,
    length: u16,
    buffer: *mut u8,
}

#[repr(C)]
struct Transfer {
    messages: *mut Message,
    count: u32,
}

/// A retained Linux controller descriptor. The composition root owns the
/// attachment, address authorization and exclusive access.
pub struct LinuxI2cProvider {
    file: Option<File>,
}

impl LinuxI2cProvider {
    /// # Safety
    /// The caller must own the named i2c-dev attachment exclusively and
    /// establish bounded, quiescent completion for its kernel adapter.
    /// Standard Linux device permissions alone do not prove either condition.
    pub unsafe fn from_owned_attachment(file: File) -> io::Result<Self> {
        if !file.metadata()?.file_type().is_char_device() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut functions: libc::c_ulong = 0;
        // The kernel synchronously writes one unsigned long to this output.
        if unsafe { libc::ioctl(file.as_raw_fd(), I2C_FUNCS, &mut functions) } < 0 {
            return Err(io::Error::last_os_error());
        }
        if functions & I2C_FUNC_I2C == 0 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(Self { file: Some(file) })
    }
}

impl I2cProvider for LinuxI2cProvider {
    fn transact(
        &mut self,
        request: &I2cTransaction<'_>,
        input: &mut [u8],
    ) -> Result<usize, I2cDisposition> {
        let Some(file) = self.file.as_ref() else {
            return Err(I2cDisposition::ProviderLost);
        };
        let read = usize::from(request.read_length());
        let output = input.get_mut(..read).ok_or(I2cDisposition::Refused)?;
        let mut messages = [
            Message {
                address: u16::from(request.address()),
                flags: 0,
                length: request.write().len() as u16,
                buffer: request.write().as_ptr().cast_mut(),
            },
            Message {
                address: u16::from(request.address()),
                flags: I2C_M_RD,
                length: u16::from(request.read_length()),
                buffer: output.as_mut_ptr(),
            },
        ];
        let start = usize::from(request.write().is_empty());
        let end = 2 - usize::from(read == 0);
        let selected = &mut messages[start..end];
        let mut transfer = Transfer {
            messages: selected.as_mut_ptr(),
            count: selected.len() as u32,
        };
        // The synchronous ioctl borrows the buffers only for the call. Linux
        // copies write data in and only copies read messages back.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), I2C_RDWR, &mut transfer) };
        if result == selected.len() as i32 {
            return Ok(read);
        }
        if result >= 0 {
            // i2c-dev reports messages transferred, not a partial byte count.
            return Err(I2cDisposition::DeviceError);
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::ENXIO) => Err(I2cDisposition::NotAcknowledged),
            Some(libc::EAGAIN) => Err(I2cDisposition::ArbitrationLost),
            Some(libc::EOPNOTSUPP) => Err(I2cDisposition::Unsupported),
            Some(libc::ETIMEDOUT) => {
                self.revoke();
                Err(I2cDisposition::TimedOut)
            }
            Some(libc::ENODEV | libc::ESHUTDOWN) => {
                self.revoke();
                Err(I2cDisposition::ProviderLost)
            }
            _ => {
                self.revoke();
                Err(I2cDisposition::DeviceError)
            }
        }
    }

    fn revoke(&mut self) {
        self.file = None;
    }
}
