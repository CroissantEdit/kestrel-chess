const fn next(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
const fn keys() -> [u64; 793] {
    let mut a = [0; 793];
    let mut s = 0x4b65737472656c;
    let mut i = 0;
    while i < 793 {
        a[i] = next(&mut s);
        i += 1;
    }
    a
}
pub const KEYS: [u64; 793] = keys();
pub fn piece(pc: u8, sq: usize) -> u64 {
    KEYS[pc as usize * 64 + sq]
}
pub fn castle(c: u8) -> u64 {
    KEYS[768 + c as usize]
}
pub fn ep(sq: usize) -> u64 {
    KEYS[784 + (sq & 7)]
}
pub const SIDE: u64 = KEYS[792];
pub fn random(s: &mut u64) -> u64 {
    next(s)
}
