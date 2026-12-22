use crate::kernel::signal::Signals;

impl Signals {
    /// Read both fields before copying the previous action to user memory.
    pub fn action(&self, sig: u64) -> (u64, u32) {
        (self.handlers[sig as usize], self.masks[sig as usize])
    }

    /// Called after valid_action and a successful copy of the input and output.
    pub fn install(&mut self, sig: u64, handler: u64, mask: u32) {
        self.handlers[sig as usize] = handler;
        self.masks[sig as usize] = mask;
    }
}
