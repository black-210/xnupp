pub const LOG_MESSAGE_CAPACITY: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    pub const fn label(self) -> &'static [u8] {
        match self {
            Self::Info => b"INFO",
            Self::Warning => b"WARN",
            Self::Error => b"ERROR",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub level: Level,
    message: [u8; LOG_MESSAGE_CAPACITY],
    length: usize,
    pub truncated: bool,
}

impl LogEntry {
    pub fn message(&self) -> &[u8] {
        &self.message[..self.length]
    }
}

pub struct LogRing<const CAPACITY: usize> {
    entries: [Option<LogEntry>; CAPACITY],
    next: usize,
    len: usize,
    dropped: u32,
}

impl<const CAPACITY: usize> LogRing<CAPACITY> {
    pub const fn new() -> Self {
        Self {
            entries: [None; CAPACITY],
            next: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn dropped(&self) -> u32 {
        self.dropped
    }

    pub fn push(&mut self, level: Level, message: &[u8]) {
        if CAPACITY == 0 {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }

        let length = core::cmp::min(message.len(), LOG_MESSAGE_CAPACITY);
        let mut stored_message = [0; LOG_MESSAGE_CAPACITY];
        stored_message[..length].copy_from_slice(&message[..length]);
        let entry = LogEntry {
            level,
            message: stored_message,
            length,
            truncated: message.len() > length,
        };

        if self.len == CAPACITY {
            self.dropped = self.dropped.saturating_add(1);
        } else {
            self.len += 1;
        }
        self.entries[self.next] = Some(entry);
        self.next = (self.next + 1) % CAPACITY;
    }

    pub fn get(&self, index: usize) -> Option<&LogEntry> {
        if index >= self.len || CAPACITY == 0 {
            return None;
        }
        let oldest = if self.len == CAPACITY { self.next } else { 0 };
        let slot = (oldest + index) % CAPACITY;
        self.entries[slot].as_ref()
    }

    pub fn iter(&self) -> impl Iterator<Item = &LogEntry> {
        (0..self.len).filter_map(move |index| self.get(index))
    }
}

impl<const CAPACITY: usize> Default for LogRing<CAPACITY> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{Level, LogRing, LOG_MESSAGE_CAPACITY};

    #[test]
    fn preserves_chronological_order_when_wrapping() {
        let mut logs = LogRing::<2>::new();
        logs.push(Level::Info, b"boot");
        logs.push(Level::Warning, b"retry");
        logs.push(Level::Error, b"failed");

        assert_eq!(logs.len(), 2);
        assert_eq!(logs.dropped(), 1);
        assert_eq!(logs.get(0).unwrap().message(), b"retry");
        assert_eq!(logs.get(1).unwrap().message(), b"failed");
        assert_eq!(logs.get(2), None);
    }

    #[test]
    fn bounds_long_messages_and_zero_capacity() {
        let mut logs = LogRing::<1>::new();
        let long_message = [b'x'; LOG_MESSAGE_CAPACITY + 1];
        logs.push(Level::Info, &long_message);

        let entry = logs.get(0).unwrap();
        assert_eq!(entry.message().len(), LOG_MESSAGE_CAPACITY);
        assert!(entry.truncated);

        let mut disabled = LogRing::<0>::new();
        disabled.push(Level::Error, b"not stored");
        assert!(disabled.is_empty());
        assert_eq!(disabled.dropped(), 1);
    }
}
