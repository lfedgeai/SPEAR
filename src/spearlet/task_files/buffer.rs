//! Actual-byte reservations survive every in-flight frozen clone.
//! 实际字节配额随所有在途冻结引用保留。
use bytes::Bytes;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tonic::Status;

#[derive(Debug)]
pub(super) struct Budget {
    used: AtomicUsize,
    maximum: usize,
}

impl Budget {
    #[cfg(test)]
    pub(super) fn used(&self) -> usize {
        self.used.load(Ordering::Acquire)
    }
    pub fn new(maximum: usize) -> Arc<Self> {
        Arc::new(Self {
            used: AtomicUsize::new(0),
            maximum,
        })
    }

    fn reserve(&self, size: usize) -> Result<(), Status> {
        self.used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(size)
                    .filter(|total| *total <= self.maximum)
            })
            .map(|_| ())
            .map_err(|_| Status::resource_exhausted("Local write buffer quota exceeded"))
    }
}

#[derive(Debug)]
struct Reservation {
    budget: Arc<Budget>,
    size: usize,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.budget.used.fetch_sub(self.size, Ordering::AcqRel);
    }
}

#[derive(Debug)]
pub(super) struct Buffer {
    bytes: Vec<u8>,
    reservation: Reservation,
    limit: usize,
}

#[derive(Debug)]
pub(super) struct Frozen {
    pub bytes: Bytes,
    pub sha256: [u8; 32],
}

impl AsRef<[u8]> for Buffer {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

impl Buffer {
    #[cfg(test)]
    pub(super) fn capacity(&self) -> usize {
        self.bytes.capacity()
    }
    pub fn new(budget: Arc<Budget>, limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            reservation: Reservation { budget, size: 0 },
            limit,
        }
    }

    pub fn write(&mut self, offset: u64, data: &[u8]) -> Result<u64, Status> {
        let offset = usize::try_from(offset).map_err(|_| Status::out_of_range("EFBIG"))?;
        let end = offset
            .checked_add(data.len())
            .filter(|end| *end <= self.limit)
            .ok_or_else(|| Status::out_of_range("EFBIG"))?;
        if offset < self.bytes.len() && end <= self.bytes.len() && self.bytes[offset..end] == *data
        {
            return Ok(end as u64);
        }
        if offset != self.bytes.len() {
            return Err(Status::aborted("Write offset conflict"));
        }
        self.reservation.budget.reserve(data.len())?;
        if self.bytes.try_reserve_exact(data.len()).is_err() {
            self.reservation
                .budget
                .used
                .fetch_sub(data.len(), Ordering::AcqRel);
            return Err(Status::resource_exhausted(
                "Cannot allocate local write buffer",
            ));
        }
        self.reservation.size += data.len();
        self.bytes.extend_from_slice(data);
        Ok(end as u64)
    }

    pub fn freeze(self) -> Arc<Frozen> {
        use sha2::{Digest, Sha256};
        Arc::new(Frozen {
            sha256: Sha256::digest(&self.bytes).into(),
            // Bytes owns the reservation, including clones retained by the HTTP body.
            // Bytes 持有配额，覆盖 HTTP 请求体保留的所有克隆。
            bytes: Bytes::from_owner(self),
        })
    }
}

#[cfg(test)]
#[path = "buffer_tests.rs"]
mod tests;
