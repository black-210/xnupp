pub const COMMAND_CAPACITY: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    bytes: [u8; COMMAND_CAPACITY],
    length: usize,
}

impl Entry {
    fn new(command: &[u8]) -> Self {
        let length = core::cmp::min(command.len(), COMMAND_CAPACITY);
        let mut bytes = [0; COMMAND_CAPACITY];
        bytes[..length].copy_from_slice(&command[..length]);
        Self { bytes, length }
    }

    fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

pub struct CommandHistory<const CAPACITY: usize> {
    entries: [Option<Entry>; CAPACITY],
    next: usize,
    len: usize,
    cursor: Option<usize>,
    draft: Option<Entry>,
}

impl<const CAPACITY: usize> CommandHistory<CAPACITY> {
    pub const fn new() -> Self {
        Self {
            entries: [None; CAPACITY],
            next: 0,
            len: 0,
            cursor: None,
            draft: None,
        }
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn push(&mut self, command: &[u8]) {
        self.reset_navigation();
        if CAPACITY == 0 || command.is_empty() {
            return;
        }

        let entry = Entry::new(command);
        let newest = (self.next + CAPACITY - 1) % CAPACITY;
        if self.len > 0 && self.entries[newest] == Some(entry) {
            return;
        }

        self.entries[self.next] = Some(entry);
        self.next = (self.next + 1) % CAPACITY;
        self.len = core::cmp::min(self.len + 1, CAPACITY);
    }

    pub fn previous(&mut self, current: &[u8]) -> Option<&[u8]> {
        if CAPACITY == 0 || self.len == 0 {
            return None;
        }

        let oldest = (self.next + CAPACITY - self.len) % CAPACITY;
        let index = match self.cursor {
            Some(cursor) if cursor == oldest => return None,
            Some(cursor) => (cursor + CAPACITY - 1) % CAPACITY,
            None => {
                self.draft = Some(Entry::new(current));
                (self.next + CAPACITY - 1) % CAPACITY
            }
        };
        self.cursor = Some(index);
        self.entries[index].as_ref().map(Entry::as_slice)
    }

    pub fn next(&mut self) -> Option<&[u8]> {
        let cursor = self.cursor?;
        let newest = (self.next + CAPACITY - 1) % CAPACITY;
        if cursor == newest {
            self.cursor = None;
            return self.draft.as_ref().map(Entry::as_slice);
        }

        let index = (cursor + 1) % CAPACITY;
        self.cursor = Some(index);
        self.entries[index].as_ref().map(Entry::as_slice)
    }

    pub fn get(&self, index: usize) -> Option<&[u8]> {
        if index >= self.len || CAPACITY == 0 {
            return None;
        }
        let oldest = (self.next + CAPACITY - self.len) % CAPACITY;
        let slot = (oldest + index) % CAPACITY;
        self.entries[slot].as_ref().map(Entry::as_slice)
    }

    pub fn reset_navigation(&mut self) {
        self.cursor = None;
        self.draft = None;
    }
}

impl<const CAPACITY: usize> Default for CommandHistory<CAPACITY> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::CommandHistory;

    #[test]
    fn navigates_history_and_restores_the_current_draft() {
        let mut history = CommandHistory::<4>::new();
        history.push(b"help");
        history.push(b"status");

        assert_eq!(history.previous(b"unfinished"), Some(&b"status"[..]));
        assert_eq!(history.previous(b"status"), Some(&b"help"[..]));
        assert_eq!(history.previous(b"help"), None);
        assert_eq!(history.next(), Some(&b"status"[..]));
        assert_eq!(history.next(), Some(&b"unfinished"[..]));
        assert_eq!(history.next(), None);
    }

    #[test]
    fn keeps_only_the_newest_entries_and_deduplicates_consecutive_commands() {
        let mut history = CommandHistory::<2>::new();
        history.push(b"one");
        history.push(b"two");
        history.push(b"two");
        history.push(b"three");

        assert_eq!(history.len(), 2);
        assert_eq!(history.get(0), Some(&b"two"[..]));
        assert_eq!(history.get(1), Some(&b"three"[..]));
    }

    #[test]
    fn handles_empty_commands_and_zero_capacity() {
        let mut history = CommandHistory::<0>::new();
        history.push(b"ignored");
        assert!(history.is_empty());
        assert_eq!(history.previous(b""), None);
        assert_eq!(history.next(), None);
    }
}
