//! The retransmission timer of RFC 6298: SRTT and RTTVAR (Jacobson/Karels), RTO = SRTT + 4 RTTVAR, exponential backoff
//! on timeout. Callers keep Karn's rule: they never sample a retransmitted packet.

/// RFC 6298 retransmission timer state (milliseconds, f64 for clarity).
#[derive(Clone, Debug)]
pub struct Rto {
    pub(crate) srtt: Option<f64>,
    pub(crate) rttvar: f64,
    pub(crate) rto: f64,
    pub(crate) backoff: u32, // exponent applied on top of rto
    min: f64,
    max: f64,
}

impl Rto {
    pub fn new(initial: f64, min: f64, max: f64) -> Self {
        Rto {
            srtt: None,
            rttvar: 0.0,
            rto: initial,
            backoff: 0,
            min,
            max,
        }
    }
    /// A VALID sample (never from a retransmitted packet, Karn). Also clears the exponential backoff.
    pub fn sample(&mut self, r: f64) {
        match self.srtt {
            None => {
                self.srtt = Some(r);
                self.rttvar = r / 2.0;
            }
            Some(s) => {
                // RTTVAR first (uses the OLD srtt), then SRTT: alpha = 1/8, beta = 1/4.
                self.rttvar = 0.75 * self.rttvar + 0.25 * (s - r).abs();
                self.srtt = Some(0.875 * s + 0.125 * r);
            }
        }
        self.rto = (self.srtt.unwrap() + (4.0 * self.rttvar).max(1.0)).clamp(self.min, self.max);
        self.backoff = 0;
    }
    /// Timeout: double (RFC 6298 rule 5.5), capped.
    pub fn on_timeout(&mut self) {
        self.backoff = (self.backoff + 1).min(10);
    }
    pub fn current(&self) -> u64 {
        (self.rto * (1u64 << self.backoff) as f64).min(self.max) as u64
    }
    /// Timer value for a packet that has already been retransmitted `n` times (per-packet backoff).
    pub fn for_attempt(&self, n: u32) -> u64 {
        (self.rto * (1u64 << n.min(10)) as f64).min(self.max) as u64
    }
}

pub fn new_rto() -> Rto {
    Rto::new(200.0, 60.0, 2000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rto_stays_inside_its_floor_and_ceiling() {
        let mut r = Rto::new(200.0, 60.0, 2000.0);
        r.sample(1.0);
        assert_eq!(r.current(), 60, "the floor");
        for _ in 0..20 {
            r.on_timeout();
        }
        assert_eq!(r.current(), 2000, "the ceiling caps the backoff");
    }

    #[test]
    fn the_per_attempt_timer_doubles_with_each_retransmission() {
        let r = Rto::new(100.0, 1.0, 1e9);
        assert_eq!(
            (r.for_attempt(0), r.for_attempt(1), r.for_attempt(3)),
            (100, 200, 800)
        );
    }
}
