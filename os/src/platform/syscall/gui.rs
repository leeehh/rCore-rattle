use crate::hal::gpu::Display;
use crate::kernel::gpu;
use crate::platform::drivers::GPU_DEVICE;
use crate::platform::mm::{MapArea, MapPermission, MapType};
use crate::platform::task::current_process;

struct RvDisplay;

impl Display for RvDisplay {
    fn framebuffer(&self) -> (u64, u64) {
        GPU_DEVICE.framebuffer()
    }

    fn map(&mut self, start: u64, end: u64, delta: u64, perm: u8) {
        current_process().inner_exclusive_access().memory_set.push(
            MapArea::new(
                (start as usize).into(),
                (end as usize).into(),
                MapType::Linear(delta as isize),
                MapPermission::from_bits(perm).unwrap(),
            ),
            None,
        );
    }

    fn flush(&mut self) {
        GPU_DEVICE.flush();
    }
}

pub fn sys_framebuffer() -> isize {
    let va = gpu::framebuffer(&mut RvDisplay);
    assert_ne!(va, 0, "Invalid framebuffer allocation");
    va as isize
}

pub fn sys_framebuffer_flush() -> isize {
    gpu::flush(&mut RvDisplay) as isize
}
