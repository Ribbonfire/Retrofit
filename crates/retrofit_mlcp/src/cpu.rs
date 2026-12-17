//! The CPU features the solver's kernels are compiled for, checked at run time. The crate itself is built for
//! baseline x86-64, so a CPU without AVX2 and FMA can load it; it just never gets a [`Avx2Fma`].

/// Proof that this CPU runs AVX2 and FMA. [`Avx2Fma::detect`] is the only way to get one, and every kernel
/// takes one, so no kernel can run where those instructions would fault.
#[derive(Clone, Copy, Debug)]
pub struct Avx2Fma(());

impl Avx2Fma {
    /// The proof, when this CPU has both features.
    pub fn detect() -> Option<Self> {
        Self::from_features(
            std::arch::is_x86_feature_detected!("avx2"),
            std::arch::is_x86_feature_detected!("fma"),
        )
    }

    fn from_features(avx2: bool, fma: bool) -> Option<Self> {
        (avx2 && fma).then_some(Self(()))
    }

    /// A guard that puts the upper YMM halves back in their initial state (VZEROUPPER) when it drops, on return
    /// and while a panic unwinds alike. Hold one across AVX code that returns to code built for SSE: on Intel since
    /// Skylake every SSE instruction on the thread pays a merge while the halves are in use (older Intel pays at
    /// each transition instead). The compiler clears them at most AVX exits but not at all of them:
    /// `ActiveSet::run` returned with them in use on an i7-10700F.
    pub(crate) fn clear_upper_ymm_on_drop(self) -> ClearUpperYmmOnDrop {
        ClearUpperYmmOnDrop(self)
    }
}

/// Clears the upper YMM halves when dropped; see [`Avx2Fma::clear_upper_ymm_on_drop`].
pub(crate) struct ClearUpperYmmOnDrop(Avx2Fma);

impl Drop for ClearUpperYmmOnDrop {
    fn drop(&mut self) {
        // SAFETY: the proof it holds says this CPU has AVX2, so it has AVX, the only feature VZEROUPPER needs.
        unsafe { zero_upper() }
    }
}

#[target_feature(enable = "avx")]
fn zero_upper() {
    std::arch::x86_64::_mm256_zeroupper();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_cpu_with_both_features_gets_the_proof() {
        assert!(Avx2Fma::from_features(true, true).is_some());
        assert!(Avx2Fma::from_features(true, false).is_none());
        assert!(Avx2Fma::from_features(false, true).is_none());
        assert!(Avx2Fma::from_features(false, false).is_none());
    }
}
