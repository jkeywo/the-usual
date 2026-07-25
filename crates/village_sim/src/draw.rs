pub(crate) fn keyed_draw(seed: u64, tick: u64, event_id: u64, purpose: u64) -> u64 {
    // A stable integer mixer rather than `Hash`, whose implementation is not
    // a simulation compatibility contract. Later action code supplies a
    // distinct event ID and purpose for each authored random decision.
    let mut value = seed
        ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ event_id.wrapping_mul(0xD1B5_4A32_D192_ED03)
        ^ purpose.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}
