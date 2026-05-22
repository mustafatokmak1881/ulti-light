/// `main` içindeki `smart_led_buffer!(N)` ile aynı olmalı.
pub const LED_COUNT: usize = 12;
pub const USB_SAFE_MAX_BRIGHTNESS: u8 = 100;

/// Miss Fortune **E — Make It Rain**.
pub const MF_E_RAIN_MS: u32 = 2000;
/// Miss Fortune **R — Bullet Time**.
pub const MF_R_RAIN_MS: u32 = 3000;

/// Master Yi **Q — Alpha Strike**: 4 darbe × ~250 ms ≈ 1 sn.
/// (Fonksiyon içinde sabit; bilgi amaçlı.)
#[allow(dead_code)]
pub const YI_Q_TOTAL_MS: u32 = 1000;
/// Master Yi **W — Meditate**: oyun içi kanal süresi (4 sn).
pub const YI_W_MEDITATE_MS: u32 = 4000;
/// Master Yi **E — Wuju Style**: oyun içi buff (5 sn).
pub const YI_E_WUJU_MS: u32 = 5000;
/// Master Yi **R — Highlander**: oyun içi buff (7 sn).
pub const YI_R_HIGHLANDER_MS: u32 = 7000;

/// Shaco **Q — Deceive**: oyun içi görünmezlik süresi (~3.5 sn).
pub const SHACO_Q_DECEIVE_MS: u32 = 3500;
/// Shaco **W — Jack In The Box**: palyaço deploy animasyonu (~1.1 sn).
/// (Fonksiyon içinde sabit; bilgi amaçlı.)
#[allow(dead_code)]
pub const SHACO_W_JACK_MS: u32 = 1100;
/// Shaco **E — Two-Shiv Poison**: zehir slow süresi (~2.5 sn).
pub const SHACO_E_POISON_MS: u32 = 2500;
/// Shaco **R — Hallucinate**: klon ömrü (18 sn — uzun blok!).
pub const SHACO_R_CLONE_MS: u32 = 18000;

// ── Lux (ışık mage'i — sarı/altın/cyan) ──
/// Lux **Q — Light Binding**: root süresi (~1.5 sn).
/// (Fonksiyon içinde sabit; bilgi amaçlı.)
#[allow(dead_code)]
pub const LUX_Q_BIND_MS: u32 = 1500;
/// Lux **W — Prismatic Barrier**: kalkan + bumerang süresi (~3 sn).
pub const LUX_W_BARRIER_MS: u32 = 3000;
/// Lux **E — Lucent Singularity**: tekillik alanı (~5 sn).
pub const LUX_E_SINGULARITY_MS: u32 = 5000;
/// Lux **R — Final Spark**: dev lazer (~1 sn).
pub const LUX_R_FINAL_SPARK_MS: u32 = 1000;

// ── Jinx (delikanlı ADC — pembe/turuncu/patlama) ──
/// Jinx **Q — Switcheroo**: hızlı pembe rafale (~0.8 sn).
#[allow(dead_code)]
pub const JINX_Q_SWITCH_MS: u32 = 800;
/// Jinx **W — Zap!**: uzun menzilli şok (~0.6 sn).
#[allow(dead_code)]
pub const JINX_W_ZAP_MS: u32 = 600;
/// Jinx **E — Flame Chompers**: yere atılan ısırgan dişler (~1.5 sn).
pub const JINX_E_CHOMPERS_MS: u32 = 1500;
/// Jinx **R — Super Mega Death Rocket**: uçuş + patlama (~2 sn).
pub const JINX_R_ROCKET_MS: u32 = 2000;

// ── Ahri (charm mage'i — pembe/magenta) ──
/// Ahri **Q — Orb of Deception**: orb gidiş+dönüş (~1.2 sn).
#[allow(dead_code)]
pub const AHRI_Q_ORB_MS: u32 = 1200;
/// Ahri **W — Fox-Fire**: 3 yörünge alevi (~3 sn).
pub const AHRI_W_FOXFIRE_MS: u32 = 3000;
/// Ahri **E — Charm**: pembe kalp çekim (~1.5 sn).
pub const AHRI_E_CHARM_MS: u32 = 1500;
/// Ahri **R — Spirit Rush**: 3 dash penceresi (~7 sn).
pub const AHRI_R_RUSH_MS: u32 = 7000;

// ── Ezreal (arcane archer — mavi/cyan) ──
/// Ezreal **Q — Mystic Shot**: mavi ok (~0.5 sn).
#[allow(dead_code)]
pub const EZREAL_Q_SHOT_MS: u32 = 500;
/// Ezreal **W — Essence Flux**: işaret süresi (~3.5 sn).
pub const EZREAL_W_FLUX_MS: u32 = 3500;
/// Ezreal **E — Arcane Shift**: blink + ok (~0.4 sn).
#[allow(dead_code)]
pub const EZREAL_E_SHIFT_MS: u32 = 400;
/// Ezreal **R — Trueshot Barrage**: dev mavi lazer (~1.5 sn).
pub const EZREAL_R_TRUESHOT_MS: u32 = 1500;

// ── Thresh (ruh savaşçısı — yeşil alev) ──
/// Thresh **Q — Death Sentence**: kanca menzili (~1.75 sn).
#[allow(dead_code)]
pub const THRESH_Q_HOOK_MS: u32 = 1750;
/// Thresh **W — Dark Passage**: fener süresi (6 sn).
pub const THRESH_W_LANTERN_MS: u32 = 6000;
/// Thresh **E — Flay**: süpürme darbesi (~1 sn).
#[allow(dead_code)]
pub const THRESH_E_FLAY_MS: u32 = 1000;
/// Thresh **R — The Box**: ruh hapishanesi (4 sn).
pub const THRESH_R_BOX_MS: u32 = 4000;

// ── Themed (paylaşılan palette) efektleri için ortak süreler ──
/// Themed W (sürdürülen kalkan/buff) süresi.
pub const THEMED_W_MS: u32 = 3500;
/// Themed R (ultimate) süresi.
pub const THEMED_R_MS: u32 = 4500;
