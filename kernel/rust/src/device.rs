pub const MAX_DEVICE_RESOURCES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Virtio,
}

impl Bus {
    pub const fn label(self) -> &'static [u8] {
        match self {
            Self::Virtio => b"virtio",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    Discovered,
    Attached,
    Suspended,
    Failed,
}

impl DeviceState {
    pub const fn label(self) -> &'static [u8] {
        match self {
            Self::Discovered => b"discovered",
            Self::Attached => b"attached",
            Self::Suspended => b"suspended",
            Self::Failed => b"failed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resource {
    pub start: u64,
    pub length: u64,
}

impl Resource {
    pub const fn new(start: u64, length: u64) -> Self {
        Self { start, length }
    }

    fn is_valid(self) -> bool {
        self.length != 0 && self.start.checked_add(self.length).is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: u32,
    pub bus: Bus,
    pub state: DeviceState,
    resources: [Option<Resource>; MAX_DEVICE_RESOURCES],
    resource_count: usize,
}

impl Device {
    pub fn resources(&self) -> impl Iterator<Item = Resource> + '_ {
        self.resources[..self.resource_count]
            .iter()
            .filter_map(|resource| *resource)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError {
    InvalidId,
    InvalidResource,
    DuplicateId,
    RegistryFull,
    NotFound,
    InvalidTransition,
    DeviceBusy,
}

impl DeviceError {
    pub const fn label(self) -> &'static [u8] {
        match self {
            Self::InvalidId => b"invalid device id",
            Self::InvalidResource => b"invalid resource range",
            Self::DuplicateId => b"device id already registered",
            Self::RegistryFull => b"device registry is full",
            Self::NotFound => b"device not found",
            Self::InvalidTransition => b"invalid device state transition",
            Self::DeviceBusy => b"device is active",
        }
    }
}

pub struct DeviceRegistry<const CAPACITY: usize> {
    slots: [Option<Device>; CAPACITY],
    len: usize,
}

impl<const CAPACITY: usize> DeviceRegistry<CAPACITY> {
    pub const fn new() -> Self {
        Self {
            slots: [None; CAPACITY],
            len: 0,
        }
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = &Device> {
        self.slots.iter().filter_map(Option::as_ref)
    }

    pub fn register(
        &mut self,
        id: u32,
        bus: Bus,
        resources: &[Resource],
    ) -> Result<(), DeviceError> {
        if id == 0 {
            return Err(DeviceError::InvalidId);
        }
        if resources.len() > MAX_DEVICE_RESOURCES || resources.iter().any(|r| !r.is_valid()) {
            return Err(DeviceError::InvalidResource);
        }
        if self.iter().any(|device| device.id == id) {
            return Err(DeviceError::DuplicateId);
        }

        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(DeviceError::RegistryFull)?;
        let mut stored_resources = [None; MAX_DEVICE_RESOURCES];
        for (destination, resource) in stored_resources.iter_mut().zip(resources.iter()) {
            *destination = Some(*resource);
        }
        *slot = Some(Device {
            id,
            bus,
            state: DeviceState::Discovered,
            resources: stored_resources,
            resource_count: resources.len(),
        });
        self.len += 1;
        Ok(())
    }

    pub fn attach(&mut self, id: u32) -> Result<(), DeviceError> {
        self.transition(id, DeviceState::Discovered, DeviceState::Attached)
    }

    pub fn suspend(&mut self, id: u32) -> Result<(), DeviceError> {
        self.transition(id, DeviceState::Attached, DeviceState::Suspended)
    }

    pub fn resume(&mut self, id: u32) -> Result<(), DeviceError> {
        self.transition(id, DeviceState::Suspended, DeviceState::Attached)
    }

    pub fn fail(&mut self, id: u32) -> Result<(), DeviceError> {
        let device = self.find_mut(id)?;
        if device.state == DeviceState::Failed {
            return Err(DeviceError::InvalidTransition);
        }
        device.state = DeviceState::Failed;
        Ok(())
    }

    pub fn unregister(&mut self, id: u32) -> Result<(), DeviceError> {
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|device| device.id == id))
            .ok_or(DeviceError::NotFound)?;
        let device = slot.as_ref().ok_or(DeviceError::NotFound)?;
        if matches!(device.state, DeviceState::Attached | DeviceState::Suspended) {
            return Err(DeviceError::DeviceBusy);
        }
        *slot = None;
        self.len -= 1;
        Ok(())
    }

    fn transition(
        &mut self,
        id: u32,
        expected: DeviceState,
        next: DeviceState,
    ) -> Result<(), DeviceError> {
        let device = self.find_mut(id)?;
        if device.state != expected {
            return Err(DeviceError::InvalidTransition);
        }
        device.state = next;
        Ok(())
    }

    fn find_mut(&mut self, id: u32) -> Result<&mut Device, DeviceError> {
        self.slots
            .iter_mut()
            .filter_map(Option::as_mut)
            .find(|device| device.id == id)
            .ok_or(DeviceError::NotFound)
    }
}

impl<const CAPACITY: usize> Default for DeviceRegistry<CAPACITY> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{Bus, DeviceError, DeviceRegistry, DeviceState, Resource};

    #[test]
    fn resource_validation_is_atomic() {
        let mut devices = DeviceRegistry::<2>::new();
        let invalid = [Resource::new(0x1000, 0x100), Resource::new(0x2000, 0)];

        assert_eq!(
            devices.register(1, Bus::Virtio, &invalid),
            Err(DeviceError::InvalidResource)
        );
        assert!(devices.is_empty());
        assert_eq!(
            devices.register(1, Bus::Virtio, &[Resource::new(u64::MAX - 3, 8)]),
            Err(DeviceError::InvalidResource)
        );
        let too_many = [Resource::new(0x1000, 1); super::MAX_DEVICE_RESOURCES + 1];
        assert_eq!(
            devices.register(1, Bus::Virtio, &too_many),
            Err(DeviceError::InvalidResource)
        );
    }

    #[test]
    fn lifecycle_enforces_valid_transitions_and_safe_removal() {
        let mut devices = DeviceRegistry::<1>::new();
        devices
            .register(7, Bus::Virtio, &[Resource::new(0x1000, 0x1000)])
            .unwrap();
        assert_eq!(devices.iter().next().unwrap().resources().count(), 1);

        assert_eq!(devices.suspend(7), Err(DeviceError::InvalidTransition));
        devices.attach(7).unwrap();
        assert_eq!(devices.unregister(7), Err(DeviceError::DeviceBusy));
        devices.suspend(7).unwrap();
        devices.resume(7).unwrap();
        assert_eq!(devices.iter().next().unwrap().state, DeviceState::Attached);
        devices.fail(7).unwrap();
        devices.unregister(7).unwrap();
        assert!(devices.is_empty());
    }

    #[test]
    fn duplicate_ids_and_capacity_are_reported() {
        let mut devices = DeviceRegistry::<1>::new();
        devices.register(1, Bus::Virtio, &[]).unwrap();

        assert_eq!(
            devices.register(1, Bus::Virtio, &[]),
            Err(DeviceError::DuplicateId)
        );
        assert_eq!(
            devices.register(2, Bus::Virtio, &[]),
            Err(DeviceError::RegistryFull)
        );
        assert_eq!(
            devices.register(0, Bus::Virtio, &[]),
            Err(DeviceError::InvalidId)
        );
    }
}
