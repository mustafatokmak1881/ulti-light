/// Must match `smart_led_buffer!(N)` in `main`.
pub const LED_COUNT: usize = 12;
pub const USB_SAFE_MAX_BRIGHTNESS: u8 = 180;

/// WiFi STA static address (home LAN). Router must be on 192.168.1.0/24.
pub const WIFI_STATIC_IP: [u8; 4] = [192, 168, 1, 99];
pub const WIFI_GATEWAY: [u8; 4] = [192, 168, 1, 1];
pub const WIFI_PREFIX_LEN: u8 = 24;
/// HTTP settings UI port (101881 is invalid — max 65535).
pub const WIFI_HTTP_PORT: u16 = 10181;

/// Embedded home Wi‑Fi (boot-time auto connect). Desktop provision later.
pub const WIFI_EMBEDDED_SSID: &str = "Galatasaray_2.4GHz";
pub const WIFI_EMBEDDED_PASSWORD: &str = "Evci1881?";

/// Miss Fortune **E — Make It Rain**.
pub const MF_E_RAIN_MS: u32 = 2000;
/// Miss Fortune **R — Bullet Time**.
pub const MF_R_RAIN_MS: u32 = 3000;

/// Master Yi **Q — Alpha Strike**: 4 strikes × ~250 ms ≈ 1 s.
/// (Fixed inside the function; informational.)
#[allow(dead_code)]
pub const YI_Q_TOTAL_MS: u32 = 1000;
/// Master Yi **W — Meditate**: in-game channel duration (4 s).
pub const YI_W_MEDITATE_MS: u32 = 4000;
/// Master Yi **E — Wuju Style**: in-game buff (5 s).
pub const YI_E_WUJU_MS: u32 = 5000;
/// Master Yi **R — Highlander**: in-game buff (7 s).
pub const YI_R_HIGHLANDER_MS: u32 = 7000;

/// Shaco **Q — Deceive**: in-game invisibility duration (~3.5 s).
pub const SHACO_Q_DECEIVE_MS: u32 = 3500;
/// Shaco **W — Jack In The Box**: clown deploy animation (~1.1 s).
/// (Fixed inside the function; informational.)
#[allow(dead_code)]
pub const SHACO_W_JACK_MS: u32 = 1100;
/// Shaco **E — Two-Shiv Poison**: poison slow duration (~2.5 s).
pub const SHACO_E_POISON_MS: u32 = 2500;
/// Shaco **R — Hallucinate**: clone lifetime (18 s — long block!).
pub const SHACO_R_CLONE_MS: u32 = 18000;

// ── Lux (light mage — yellow/gold/cyan) ──
/// Lux **Q — Light Binding**: root duration (~1.5 s).
/// (Fixed inside the function; informational.)
#[allow(dead_code)]
pub const LUX_Q_BIND_MS: u32 = 1500;
/// Lux **W — Prismatic Barrier**: shield + boomerang duration (~3 s).
pub const LUX_W_BARRIER_MS: u32 = 3000;
/// Lux **E — Lucent Singularity**: singularity field (~5 s).
pub const LUX_E_SINGULARITY_MS: u32 = 5000;
/// Lux **R — Final Spark**: giant laser (~1 s).
pub const LUX_R_FINAL_SPARK_MS: u32 = 1000;

// ── Jinx (chaotic ADC — pink/orange/explosion) ──
/// Jinx **Q — Switcheroo**: fast pink burst (~0.8 s).
#[allow(dead_code)]
pub const JINX_Q_SWITCH_MS: u32 = 800;
/// Jinx **W — Zap!**: long-range shock (~0.6 s).
#[allow(dead_code)]
pub const JINX_W_ZAP_MS: u32 = 600;
/// Jinx **E — Flame Chompers**: ground-placed biting teeth (~1.5 s).
pub const JINX_E_CHOMPERS_MS: u32 = 1500;
/// Jinx **R — Super Mega Death Rocket**: flight + explosion (~2 s).
pub const JINX_R_ROCKET_MS: u32 = 2000;

// ── Ahri (charm mage — pink/magenta) ──
/// Ahri **Q — Orb of Deception**: orb out+back (~1.2 s).
#[allow(dead_code)]
pub const AHRI_Q_ORB_MS: u32 = 1200;
/// Ahri **W — Fox-Fire**: 3 orbiting flames (~3 s).
pub const AHRI_W_FOXFIRE_MS: u32 = 3000;
/// Ahri **E — Charm**: pink heart pull (~1.5 s).
pub const AHRI_E_CHARM_MS: u32 = 1500;
/// Ahri **R — Spirit Rush**: 3 dash windows (~7 s).
pub const AHRI_R_RUSH_MS: u32 = 7000;

// ── Ezreal (arcane archer — blue/cyan) ──
/// Ezreal **Q — Mystic Shot**: blue bolt (~0.5 s).
#[allow(dead_code)]
pub const EZREAL_Q_SHOT_MS: u32 = 500;
/// Ezreal **W — Essence Flux**: mark duration (~3.5 s).
pub const EZREAL_W_FLUX_MS: u32 = 3500;
/// Ezreal **E — Arcane Shift**: blink + bolt (~0.4 s).
#[allow(dead_code)]
pub const EZREAL_E_SHIFT_MS: u32 = 400;
/// Ezreal **R — Trueshot Barrage**: giant blue laser (~1.5 s).
pub const EZREAL_R_TRUESHOT_MS: u32 = 1500;

// ── Thresh (soul warden — green flame) ──
/// Thresh **Q — Death Sentence**: hook range (~1.75 s).
#[allow(dead_code)]
pub const THRESH_Q_HOOK_MS: u32 = 1750;
/// Thresh **W — Dark Passage**: lantern duration (6 s).
pub const THRESH_W_LANTERN_MS: u32 = 6000;
/// Thresh **E — Flay**: sweep strike (~1 s).
#[allow(dead_code)]
pub const THRESH_E_FLAY_MS: u32 = 1000;
/// Thresh **R — The Box**: soul prison (4 s).
pub const THRESH_R_BOX_MS: u32 = 4000;

/// Yasuo **W — Wind Wall**: barrier duration (~2.5 s).
pub const YASUO_W_WALL_MS: u32 = 2500;
/// Yasuo **R — Last Breath**: knockup slam (~1.8 s).
pub const YASUO_R_LAST_BREATH_MS: u32 = 1800;

// ── Zed (shadow assassin — crimson / void purple) ──
/// Zed **Q — Razor Shuriken**: triple shuriken flash (~0.4 s).
#[allow(dead_code)]
pub const ZED_Q_SHURIKEN_MS: u32 = 400;
/// Zed **W — Living Shadow**: shadow deploy + swap window (~2.5 s).
pub const ZED_W_SHADOW_MS: u32 = 2500;
/// Zed **E — Shadow Slash**: 360° slash burst (~0.35 s).
#[allow(dead_code)]
pub const ZED_E_SLASH_MS: u32 = 350;
/// Zed **R — Death Mark**: mark + pop (~2 s).
pub const ZED_R_DEATH_MARK_MS: u32 = 2000;

// ── Teemo (scout — blind / speed / poison / mushroom) ──
/// Teemo **Q — Blinding Dart**: blind flash (~0.5 s).
#[allow(dead_code)]
pub const TEEMO_Q_BLIND_MS: u32 = 500;
/// Teemo **W — Move Quick**: vanish + dark-blue stealth hold (~3.5 s).
pub const TEEMO_W_SPEED_MS: u32 = 3500;
/// Teemo **E — Toxic Shot**: venom coat pulse (~1.0 s).
#[allow(dead_code)]
pub const TEEMO_E_POISON_MS: u32 = 1000;
/// Teemo **R — Noxious Trap**: mushroom plant (~1.8 s).
pub const TEEMO_R_TRAP_MS: u32 = 1800;

// ── Anivia (freljord ice mage) ──
/// Anivia **W — Crystallize**: ice wall (~3 s).
pub const ANIVIA_W_WALL_MS: u32 = 3000;
/// Anivia **R — Glacial Storm**: blizzard channel (~4.8 s).
pub const ANIVIA_R_STORM_MS: u32 = 4800;

// ── Shared durations for themed (shared palette) effects ──
/// Themed W (sustained shield/buff) duration.
pub const THEMED_W_MS: u32 = 3500;
/// Themed R (ultimate) duration.
pub const THEMED_R_MS: u32 = 4500;
