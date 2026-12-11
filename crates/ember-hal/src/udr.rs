// SPDX-License-Identifier: MIT OR Apache-2.0

//! Generic Ultra Dynamic Range (UDR) spike-free transition sequencer.
//!
//! Coordinates monotonic updates across cumulative current-sense paths, selectable DAC voltage
//! references, and an 8-bit DAC setpoint without blanking `DAC0` to `0` on active transitions.
//! Board-specific ramp tables and path limits belong in each board crate.

/// DAC reference voltage range selection.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum DacVref {
    V055 = 0,
    V250 = 2,
}

/// Complete UDR hardware output state (`path_rank`, `VREF`, and `DAC` code).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct UdrState {
    /// Cumulative active current-sense paths (`0` = all off, `1..=N` cumulative).
    pub path_rank: u8,
    pub vref: DacVref,
    pub dac: u8,
}

impl UdrState {
    pub const OFF: Self = Self {
        path_rank: 0,
        vref: DacVref::V055,
        dac: 0,
    };
}

/// Hardware primitive writes and inter-step settle hook used by [`execute_udr_transition`].
pub trait UdrIo {
    fn set_dac(&mut self, dac: u8);
    fn set_vref(&mut self, vref: DacVref);
    fn set_path_rank(&mut self, rank: u8);
    fn delay_settle_us(&mut self, us: u8);
}

/// Transitions between active UDR levels monotonically (lowering current-increasing terms
/// first, settling `15 us`, then raising remaining terms) without blanking `DAC` to `0`.
pub fn execute_udr_transition<I: UdrIo>(io: &mut I, from: UdrState, to: UdrState) -> UdrState {
    if from == to {
        return to;
    }
    if from.path_rank == to.path_rank && from.vref == to.vref {
        io.set_dac(to.dac);
        return to;
    }
    io.set_dac(from.dac.min(to.dac));
    io.set_vref(DacVref::V055);
    io.set_path_rank(from.path_rank.min(to.path_rank));
    io.delay_settle_us(15);
    io.set_path_rank(to.path_rank);
    io.set_dac(to.dac);
    io.set_vref(to.vref);
    to
}
