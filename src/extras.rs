//! Small tables behind options that are off until the user asks for them.

/// Chat shorthand. Only forms with one usual reading.
const CHAT: &str = "ko không|k không|hok không|dc được|đc được|dk được|vs với|cx cũng|cg cũng|\
    ntn như thế nào|lm làm|ng người|nk nhỉ|bn bao nhiêu|bh bây giờ|bjo bây giờ|\
    trc trước|nc nước|nch nói chuyện|ns nói|nv nhân viên|tn tin nhắn|nt nhắn tin|sn sinh nhật|\
    mn mọi người|mng mọi người|mk mình|mik mình|ck chồng|vk vợ|ny người yêu|\
    bt bình thường|bth bình thường|tr trời|nma nhưng mà|nhma nhưng mà|vđ vấn đề|vd ví dụ|\
    hs học sinh|sv sinh viên|gv giáo viên|cty công ty|cv công việc|cviec công việc|đt điện thoại|\
    sđt số điện thoại|sdt số điện thoại|đhqg đại học quốc gia|kq kết quả|kh khách hàng|\
    tks cảm ơn|cmt bình luận|lquan liên quan|hnay hôm nay|hqua hôm qua|tgian thời gian|\
    ctrinh chương trình|qtrong quan trọng|kbt không biết|chx chưa|thui thôi|đg đang|\
    ns nói|nhg nhưng|vch vãi chưởng|gđ gia đình|tq trung quốc|vn việt nam|hn hà nội|\
    sg sài gòn|tphcm thành phố hồ chí minh";

const LATEX: &str = "alpha α|beta β|gamma γ|delta δ|epsilon ε|zeta ζ|eta η|theta θ|iota ι|\
    kappa κ|lambda λ|mu μ|nu ν|xi ξ|pi π|rho ρ|sigma σ|tau τ|upsilon υ|phi φ|chi χ|psi ψ|\
    omega ω|Gamma Γ|Delta Δ|Theta Θ|Lambda Λ|Xi Ξ|Pi Π|Sigma Σ|Phi Φ|Psi Ψ|Omega Ω|\
    times ×|div ÷|pm ±|mp ∓|cdot ·|ast ∗|star ⋆|circ ∘|bullet •|leq ≤|le ≤|geq ≥|ge ≥|neq ≠|\
    ne ≠|approx ≈|equiv ≡|sim ∼|simeq ≃|cong ≅|propto ∝|ll ≪|gg ≫|infty ∞|partial ∂|nabla ∇|\
    sum ∑|prod ∏|int ∫|iint ∬|iiint ∭|oint ∮|sqrt √|in ∈|notin ∉|ni ∋|subset ⊂|supset ⊃|\
    subseteq ⊆|supseteq ⊇|cup ∪|cap ∩|emptyset ∅|varnothing ∅|setminus ∖|forall ∀|exists ∃|\
    nexists ∄|neg ¬|land ∧|wedge ∧|lor ∨|vee ∨|oplus ⊕|otimes ⊗|perp ⊥|parallel ∥|mid ∣|\
    angle ∠|triangle △|degree °|prime ′|to →|rightarrow →|leftarrow ←|uparrow ↑|downarrow ↓|\
    leftrightarrow ↔|Rightarrow ⇒|implies ⇒|Leftarrow ⇐|Leftrightarrow ⇔|iff ⇔|mapsto ↦|\
    ldots …|dots …|cdots ⋯|vdots ⋮|ddots ⋱|therefore ∴|because ∵|Re ℜ|Im ℑ|aleph ℵ|hbar ℏ|\
    ell ℓ|langle ⟨|rangle ⟩|lceil ⌈|rceil ⌉|lfloor ⌊|rfloor ⌋|varepsilon ϵ|varphi ϕ|\
    vartheta ϑ|checkmark ✓|dagger †|euro €|pounds £|copyright ©|R ℝ|N ℕ|Z ℤ|Q ℚ|C ℂ";

fn find(table: &'static str, key: &str) -> Option<&'static str> {
    table
        .split('|')
        .filter_map(|entry| entry.split_once(' '))
        .find(|(k, _)| *k == key)
        .map(|(_, text)| text)
}
pub(crate) fn chat(word: &str) -> Option<&'static str> {
    find(CHAT, &word.to_lowercase())
}
/// The symbol of a command without its backslash. Capitals matter.
pub(crate) fn latex(name: &str) -> Option<&'static str> {
    find(LATEX, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_well_formed() {
        for table in [CHAT, LATEX] {
            for entry in table.split('|') {
                let (key, text) = entry.split_once(' ').expect(entry);
                assert!(!key.is_empty() && !text.trim().is_empty(), "{entry}");
                assert!(!text.starts_with(' ') && !text.contains("  "), "{entry}");
            }
        }
        assert_eq!(latex("Omega"), Some("Ω"));
        assert_eq!(latex("omega"), Some("ω"));
        assert_eq!(chat("KO"), Some("không"));
        assert_eq!(chat("xin"), None);
    }
}
