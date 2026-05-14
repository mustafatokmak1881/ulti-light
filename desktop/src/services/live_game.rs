//! Maç içi olaylar: **Q/W/E/R**, **oto atış (fiziksel hasar sayacı)**, can / mana eşikleri (`allgamedata`). **LCU değil** — yetenekler **`127.0.0.1:2999/liveclientdata/allgamedata`** CD/mana/olaylarından çıkarılır.
//!
//! - **HTTPS 2999** — kısa aralıklı poll (bu API için resmi WebSocket yok). Varsayılan **`ULTI_LIGHT_GAME_POLL_MS=50`**; önceki örnekle farkları görmek için **`ULTI_LIGHT_GAME_DIFF_LOG=1`** (konsola `[GAME-DIFF]` satırları). MF Q/W/E **aynı tick’te birden fazla aday** olduğunda belirsizlik uyarısı: **`ULTI_LIGHT_UNCERTAIN_ABILITY_LOG=1`** → `[ABILITY-UNCERTAIN]`.
//! - Yetenek: CD sıfıra yakınken artış, “sıçrama” eşikleri, iç içe JSON’dan CD okuma; Q/W/E için ek sıçrama
//!   ve (CD hâlâ ~0 görünürken) diğer slotlar sabitken **mana düşümü** ipucu (`QWE_MANA_CD_NOW_MAX` gecikmeli API için gevşek).
//!   Master Yi **E**: mana yolu + CD bir arada tutulur; Wuju sık sık mana/CD göstermez → `abilities.E` JSON parmak izi ile toggle da yakalanır. R için ayrıca olay listesi + mana ipucu.
//! - **Miss Fortune Q/W/E:** Aynı poll’da birden fazla `fire` ise aday listesi; **kenar (hazır→CD)**, sonra **en büyük Δ**, sonra (yeterince ayrışırsa) **mana düşümüne yakın tipik maliyet**. Hâlâ birden fazla aday eşitse **hiçbiri seçilmez**. **MF R olay-akışı + sürekli `Events` güncellenmesinde** küçük R CD gürültüsü ile sahte ulti oluşması kökünü kesmek için olay-ipucunu **ΔR CD ≥ `MF_R_CD_DELTA_MIN`** ile birlikte kullanıyoruz (`r_hint` tek başına QWE listesi silmeye yetmez). **E vs R:** `mana_lost >= MF_MISS_FORTUNE_R_MANA_DROP_MIN` (~98) ile QWE mana/E sıçrama; R mana/CD ayrı.
//! - **Oto atış:** `championStats` içinde `physicalDamageDealt` / `physicalDamageDealtToChampions` (varsa) artışı;
//!   aynı tick’te yetenek algısı yoksa ve debounce geçtiyse olay üretilir (API’de alan yoksa sessiz kalır).
//! - **Şampiyona vuruş:** `*DealtToChampions` + `totalDamageDealtToChampions` (varsa). Swiftplay / bazı modlarda bu alanlar **hiç gelmez** → vuruş LED’i devreye giremez; isteğe bağlı yedek: `ULTI_LIGHT_STRIKE_TOTAL_DEALT=1` (tüm hedeflere hasar, minyon gürültüsü olabilir).
//! - **Cooldown yok:** `abilities` içinde CD alanı yoksa tüm CD’ler 0 kalır; Master Yi için **mana maliyeti + öncelik** ile tek slot tahmini (Wuju / Swiftplay).
//! - Q/W/E ve R için **mana düşümü** ipuçları yalnızca `resourceType == MANA` iken kullanılır; Yasuo (WIND/flow)
//!   gibi kaynaklarda `resourceValue` oynayınca yanlış yetenek + “ateşte LED yok” (yetenek sanılıp AA kesilir) oluşmaz.
//! - **Recall:** Snapshot (`isRecalling`/`isBacking`…) + olay akışı; oyuncu adı ile eşleşmezse yerelleştirme yüzünden bile summoner/`riotId` string’leri denenir.
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";
const PLAYER_SUMMONER_SPELLS: &str = "https://127.0.0.1:2999/liveclientdata/playersummonerspells";
const ABILITY_KEYS: [&str; 4] = ["Q", "W", "E", "R"];
/// “Hazır” kabulü (API float + bir tick gecikme).
const CD_EPS: f64 = 0.08;
/// Önceki CD küçükken, bir karede büyük artış = kullanım (0 okuması kaçtıysa).
const CD_SPIKE_PREV_MAX: f64 = 0.35;
const CD_SPIKE_DELTA_MIN: f64 = 0.55;
const CD_SPIKE_NOW_MIN: f64 = 0.45;
/// Q/W/E: CD bir karede küçük artışla gelir (API gecikmesi); R’de genel `CD_SPIKE_*` + ult kuralları.
const QWE_SPIKE_PREV_MAX: f64 = 1.6;
const QWE_SPIKE_DELTA_MIN: f64 = 0.18;
const QWE_SPIKE_NOW_MIN: f64 = 0.28;
/// Q/W/E: API CD ~0 iken mana düşümü (diğer slotların CD’si bu tick’te sıçramadan).
const QWE_MANA_DROP_MIN: f64 = 38.0;
const QWE_MANA_DROP_MAX: f64 = 118.0;
/// Q/W/E mana ipucunda “diğer slot CD’si bu tick’te sıçramadı” toleransı (saniye).
const OTHER_SLOT_CD_STABLE_EPS: f64 = 0.04;
/// Q/W/E mana ipucu: API’de CD hâlâ çok küçük kabulü (Live Client bazen bir tick geciktirir).
const QWE_MANA_CD_NOW_MAX: f64 = 0.55;
/// E slotu için mana ipucu alt sınırı (Q/W’den düşük maliyetli E’ler; örn. Master Yi Wuju ~50).
const QWE_MANA_DROP_MIN_E_SLOT: f64 = 18.0;
/// R: ulti ile birlikte görülen tipik tek tick mana düşümü alt sınırı (genel şampiyonlar).
const R_MANA_DROP_MIN: f64 = 90.0;
/// Miss Fortune **Bullet Time** ~100 mana; **Make It Rain** üst seviye ~90. `> 100.5` tek tick’te 100 mana düşümünde R’yi kaçırıp E sıçraması kalıyordu.
const MF_MISS_FORTUNE_R_MANA_DROP_MIN: f64 = 98.0;
/// MF: önceki poll’da R hazırsa ve bu poll’da CD **belirgin** sıçradıysa R + QWE temizlik.
const MF_R_CD_PREV_READY_MAX: f64 = 1.8;
/// Hazır R’de `≈0.1→≈0.2` API gürültüsü küçük Δ ile QWE adayları siliniyordu; gerçek R tek örneklemde çok daha büyük Δ verir.
const MF_R_CD_DELTA_MIN: f64 = 2.0;
/// MF Double Up bazen küçük Δ / düşük `now` ile gelir; ana `spike_qwe` Q’yu kaçırabiliyordu.
const MF_Q_SPIKE_DELTA_MIN: f64 = 0.12;
const MF_Q_SPIKE_NOW_MIN: f64 = 0.22;

const AA_DAMAGE_STAT_KEYS: [&str; 2] =
    ["physicalDamageDealt", "physicalDamageDealtToChampions"];
/// Tek poll’da “fiziksel hasar arttı” eşiği (gürültü / kayan nokta).
const AA_DAMAGE_DELTA_MIN: f64 = 2.5;
/// Aynı tick’te birleşen çok büyük sıçramaları atış sayma (yetenek burst vb.).
const AA_DAMAGE_DELTA_MAX: f64 = 900.0;
/// Ardışık oto-atış LED’leri arası minimum süre.
const AA_DEBOUNCE: Duration = Duration::from_millis(170);
/// Aynı skill için tekrar LED tetiklerini filtrele.
const ABILITY_DEBOUNCE: Duration = Duration::from_millis(120);
const RECALL_LED_DEBOUNCE: Duration = Duration::from_millis(2500);
/// CD’siz modda mana düşümü bazen birkaç tick’e bölünür (~12 + ~38 vb.); Yi tahmini için toplama penceresi.
const YI_MANA_ACC_WINDOW: Duration = Duration::from_millis(220);
/// Şampiyona hasar sayaç artışı (minion hariç); DoT gürültüsünü kesmek için alt sınır.
const STRIKE_DELTA_MIN: f64 = 2.0;
const STRIKE_DELTA_MAX: f64 = 4000.0;
const STRIKE_DEBOUNCE: Duration = Duration::from_millis(95);
/// Miss Fortune yetenek LED’inden sonra gelen `ChampionStrike` (kılıç); hasar API’si çoğu kez **sonraki** poll’da artar.
const MF_STRIKE_SUPPRESS_AFTER_ABILITY: Duration = Duration::from_millis(480);
/// `ULTI_LIGHT_STRIKE_TOTAL_DEALT=1` iken fizik+büyü+gerçek toplam hasar (minyon dahil) eşiği.
const STRIKE_TOTAL_DEALT_DELTA_MIN: f64 = 45.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilitySlot {
    Q,
    W,
    E,
    R,
}

impl AbilitySlot {
    fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::Q),
            1 => Some(Self::W),
            2 => Some(Self::E),
            3 => Some(Self::R),
            _ => None,
        }
    }

    pub fn as_char(self) -> char {
        match self {
            Self::Q => 'Q',
            Self::W => 'W',
            Self::E => 'E',
            Self::R => 'R',
        }
    }

}

/// Klavye **D** / **F** yuvaları (çoğunlukla sol/sağ büyücü; API’de genelde birinci / ikinci büyücü).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummonerSlot {
    D,
    F,
}

impl SummonerSlot {
    fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::D),
            1 => Some(Self::F),
            _ => None,
        }
    }

    pub fn as_char(self) -> char {
        match self {
            Self::D => 'D',
            Self::F => 'F',
        }
    }
}

#[derive(Debug, Clone)]
pub enum GameplayEvent {
    AbilityCast {
        slot: AbilitySlot,
        /// Maç içi Q/W/E/R: yalnızca Miss Fortune iken seri `Q`/`W`/`E`/`R` gönderilir.
        miss_fortune_ability_leds: bool,
    },
    /// Sağ tık / oto atış ipucu (`physicalDamageDealt*`).
    BasicAttack,
    /// Recall kanalı / eve dönüş (Live Client olayı veya `recall` alanı yükselen kenar).
    RecallStarted,
    /// Şampiyonlara verilen toplam hasar arttı (minyona değil).
    ChampionStrike,
    Died,
    HpLow { pct: u8 },
    HpRecovered { pct: u8 },
    ManaLow { pct: u8 },
    ManaRecovered { pct: u8 },
    /// Büyücü D veya F kullanımı (CD yükselen kenar / sıçrama); konsolda loglanır, NeoPixel yok.
    SummonerCast {
        slot: SummonerSlot,
        miss_fortune_ability_leds: bool,
    },
}

#[derive(Clone, Copy)]
struct GameDiffSnapshot {
    cds: [f64; 4],
    levels: [u64; 4],
    mp: f64,
    hp_pct: u8,
    mp_pct: u8,
    recall_shallow: bool,
    recall_blob: bool,
    events_max_id: i64,
    abilities_fp: u64,
    focal_lc_len: usize,
}

impl GameDiffSnapshot {
    fn capture(json: &Value) -> Self {
        let (hp_pct, mp_pct, current_mp) = read_hp_mp_pct(json);
        let (levels, cds) = read_ability_levels_cds(json);
        let focal_lc = focal_player_recall_snapshot_lc(json);
        let focal_lc_len = focal_lc.len();
        let recall_blob = snapshot_hints_recalling_active(&focal_lc);
        Self {
            cds,
            levels,
            mp: current_mp,
            hp_pct,
            mp_pct,
            recall_shallow: shallow_recalling_active(json),
            recall_blob,
            events_max_id: json_events_max_id(json),
            abilities_fp: json_subtree_fp(json, &["activePlayer", "abilities"]),
            focal_lc_len,
        }
    }
}

fn game_diff_log_enabled() -> bool {
    std::env::var("ULTI_LIGHT_GAME_DIFF_LOG").map(|v| v == "1" || v.eq_ignore_ascii_case("true")).unwrap_or(false)
}

fn uncertain_ability_log_enabled() -> bool {
    std::env::var("ULTI_LIGHT_UNCERTAIN_ABILITY_LOG")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn hash_json_str(s: &str) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn json_subtree_fp(json: &Value, path: &[&str]) -> u64 {
    let mut cur = json;
    for seg in path {
        let Some(next) = cur.get(*seg) else {
            return 0;
        };
        cur = next;
    }
    serde_json::to_string(cur)
        .map(|s| hash_json_str(&s))
        .unwrap_or(0)
}

fn json_events_max_id(json: &Value) -> i64 {
    json.get("events")
        .and_then(|e| e.get("Events"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|ev| ev.get("EventID").and_then(|x| x.as_i64()))
                .max()
                .unwrap_or(-1)
        })
        .unwrap_or(-1)
}

fn diff_game_snapshots(prev: &GameDiffSnapshot, cur: &GameDiffSnapshot) -> Vec<String> {
    let mut lines = Vec::new();
    const CD_EPS_DIFF: f64 = 0.03;

    if prev.recall_shallow != cur.recall_shallow {
        lines.push(format!(
            "recall_shallow: {} → {}",
            prev.recall_shallow, cur.recall_shallow
        ));
    }
    if prev.recall_blob != cur.recall_blob {
        lines.push(format!(
            "recall_blob_hint: {} → {}",
            prev.recall_blob, cur.recall_blob
        ));
    }

    if cur.events_max_id != prev.events_max_id {
        lines.push(format!(
            "events_max_id: {} → {}",
            prev.events_max_id, cur.events_max_id
        ));
    }

    if prev.abilities_fp != cur.abilities_fp {
        lines.push(format!(
            "abilities_fp: {:016x} → {:016x}",
            prev.abilities_fp, cur.abilities_fp
        ));
    }

    if prev.focal_lc_len != cur.focal_lc_len {
        lines.push(format!(
            "focal_recall_snippet_chars: {} → {}",
            prev.focal_lc_len, cur.focal_lc_len
        ));
    }

    let slots = ['Q', 'W', 'E', 'R'];
    for i in 0..4 {
        if prev.levels[i] != cur.levels[i] {
            lines.push(format!(
                "{} level: {} → {}",
                slots[i], prev.levels[i], cur.levels[i]
            ));
        }
        if (prev.cds[i] - cur.cds[i]).abs() > CD_EPS_DIFF {
            lines.push(format!(
                "{} cd_s: {:.3} → {:.3} (Δ{:+.3})",
                slots[i],
                prev.cds[i],
                cur.cds[i],
                cur.cds[i] - prev.cds[i]
            ));
        }
    }

    const MP_EPS: f64 = 0.5;
    if (prev.mp - cur.mp).abs() > MP_EPS {
        lines.push(format!(
            "resource_value: {:.1} → {:.1} (Δ{:+.1})",
            prev.mp,
            cur.mp,
            cur.mp - prev.mp
        ));
    }

    let hp_delta = hp_pct_delta_signed(prev.hp_pct, cur.hp_pct);
    if hp_delta.unsigned_abs() >= 4 {
        lines.push(format!(
            "hp_pct: {} → {} (Δ{hp_delta:+})",
            prev.hp_pct, cur.hp_pct
        ));
    }

    let mp_delta = mp_pct_delta_signed(prev.mp_pct, cur.mp_pct);
    if mp_delta.unsigned_abs() >= 5 {
        lines.push(format!(
            "mp_pct: {} → {} (Δ{mp_delta:+})",
            prev.mp_pct, cur.mp_pct
        ));
    }

    lines
}

fn hp_pct_delta_signed(a: u8, b: u8) -> i32 {
    i32::from(a) - i32::from(b)
}

fn mp_pct_delta_signed(a: u8, b: u8) -> i32 {
    i32::from(a) - i32::from(b)
}

/// Miss Fortune: aynı poll’da birden fazla Q/W/E `fire` — domine önce; yoksa tek **hazır→CD** veya net **max Δ**.
fn mf_pick_best_qwe_candidate(
    cands: &[(usize, f64, bool)],
    mana_lost: f64,
    use_mana_for_tie: bool,
) -> Option<(usize, f64, bool)> {
    if cands.is_empty() {
        return None;
    }
    // Kabaca MF Q/W/E mana (orta seviye; yalnızca Δ eşitliğinde ve net ayrışmada).
    const HINT_COST: [f64; 3] = [55.0, 38.0, 88.0];
    const UNIQUE_MAX_GAP: f64 = 0.02;
    let edged: Vec<(usize, f64, bool)> = cands.iter().filter(|c| c.2).copied().collect();
    let pool: &[(usize, f64, bool)] = if !edged.is_empty() {
        edged.as_slice()
    } else {
        cands
    };
    if pool.len() == 1 {
        return Some(pool[0]);
    }
    let undominated: Vec<(usize, f64, bool)> = pool
        .iter()
        .copied()
        .filter(|&c| {
            !pool.iter().any(|&o| {
                o != c && mf_qwe_strictly_prefers(o, c, mana_lost, use_mana_for_tie, &HINT_COST)
            })
        })
        .collect();
    if undominated.len() == 1 {
        return Some(undominated[0]);
    }
    let edge_only: Vec<(usize, f64, bool)> = undominated.iter().filter(|c| c.2).copied().collect();
    if edge_only.len() == 1 {
        return Some(edge_only[0]);
    }
    let mut sorted = undominated;
    sorted.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    if sorted.len() >= 2 && sorted[0].1 > sorted[1].1 + UNIQUE_MAX_GAP {
        return Some(sorted[0]);
    }
    None
}

/// `a` b’ye göre **kesin** tercih mi (eşitlikte hayır — varsayılan slot yok).
fn mf_qwe_strictly_prefers(
    a: (usize, f64, bool),
    b: (usize, f64, bool),
    mana_lost: f64,
    use_mana_for_tie: bool,
    cost: &[f64; 3],
) -> bool {
    const D_EPS: f64 = 1e-3;
    const M_MATCH: f64 = 12.0;
    if a.1 > b.1 + D_EPS {
        return true;
    }
    if b.1 > a.1 + D_EPS {
        return false;
    }
    if use_mana_for_tie && mana_lost >= 15.0 {
        let (Some(&ca), Some(&cb)) = (cost.get(a.0), cost.get(b.0)) else {
            return false;
        };
        let ea = (mana_lost - ca).abs();
        let eb = (mana_lost - cb).abs();
        if (ea - eb).abs() > M_MATCH {
            return ea < eb;
        }
    }
    false
}

#[derive(Default)]
struct GameMachine {
    last_cd: [f64; 4],
    cd_warmed_up: bool,
    last_mp: f64,
    /// İşlenmiş en yüksek `events.Events[].EventID` (R ipucu + recall taraması).
    last_event_id: i64,
    first_sample: bool,
    hp_low: bool,
    dead: bool,
    mana_low: bool,
    /// `physicalDamageDealt*` en yüksek değeri (yoksa `None` = oto atış devre dışı).
    last_physical_damage: Option<f64>,
    last_basic_attack_led: Option<Instant>,
    last_ability_led: [Option<Instant>; 4],
    last_damage_to_champions: Option<f64>,
    last_champion_strike_led: Option<Instant>,
    /// `ULTI_LIGHT_STRIKE_TOTAL_DEALT` yedeği: tüm hedeflere toplam hasar.
    last_total_damage_dealt: Option<f64>,
    /// Swiftplay: mana maliyeti birden fazla örneklemde bölünür → Yi için kısa süreli toplam.
    yi_mana_acc: f64,
    yi_mana_acc_since: Option<Instant>,
    recall_flag_prev: bool,
    last_recall_led: Option<Instant>,
    /// İlk başarılı `events.Events` görülünce max EventID yazılır — geçmiş olaylar recall olarak tekrar oynanmaz.
    events_bootstrapped: bool,
    /// Ardışık poll karşılaştırması (`ULTI_LIGHT_GAME_DIFF_LOG`).
    diff_prev: Option<GameDiffSnapshot>,
    yi_e_fp_initialized: bool,
    last_yi_e_fingerprint: u64,
    /// Büyücü D (0) / F (1) kalan CD (yetenek CD’si ile aynı `ability_cooldown` ailesi).
    last_sum_cd: [f64; 2],
    last_summoner_led: [Option<Instant>; 2],
    /// Miss Fortune Q/W/E/R LED tetiklendi — `ChampionStrike` kısa süre bastırılır.
    last_miss_fortune_ability_led: Option<Instant>,
}

impl GameMachine {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn try_emit_recall(&mut self, out: &mut Vec<GameplayEvent>) {
        let now = Instant::now();
        let ok = match self.last_recall_led {
            None => true,
            Some(t) => now.duration_since(t) >= RECALL_LED_DEBOUNCE,
        };
        if !ok {
            return;
        }
        self.last_recall_led = Some(now);
        out.push(GameplayEvent::RecallStarted);
    }

    fn update(&mut self, json: &Value, summoner_spell_doc: Option<&Value>) -> Vec<GameplayEvent> {
        let mut out = Vec::new();

        if game_diff_log_enabled() {
            let snap = GameDiffSnapshot::capture(json);
            if let Some(ref prev) = self.diff_prev {
                for line in diff_game_snapshots(prev, &snap) {
                    println!("[GAME-DIFF] {line}");
                }
            }
            self.diff_prev = Some(snap);
        } else {
            self.diff_prev = None;
        }

        let (hp_pct, mp_pct, current_mp) = read_hp_mp_pct(json);
        let (levels, cds) = read_ability_levels_cds(json);

        if !self.cd_warmed_up {
            self.last_cd = cds;
            self.last_sum_cd = read_summoner_spell_cds(json, summoner_spell_doc);
            self.cd_warmed_up = true;
        } else if self.first_sample {
            let r_from_events =
                process_event_feed_for_r_and_recall(json, self, &levels, &cds, &mut out);
            self.detect_recall_snapshot_edges(json, &mut out);
            self.detect_ability_casts(json, levels, cds, current_mp, r_from_events, &mut out);
            let e_led_this_tick = out.iter().any(|e| {
                matches!(
                    e,
                    GameplayEvent::AbilityCast {
                        slot: AbilitySlot::E,
                        ..
                    }
                )
            });
            if !e_led_this_tick {
                self.detect_yi_wuju_e_fingerprint(json, levels, &mut out);
            }
            let ability_fired = out
                .iter()
                .any(|e| matches!(e, GameplayEvent::AbilityCast { .. }));
            if !ability_fired {
                self.detect_basic_attack_damage(json, &mut out);
            }
            // Büyücü D/F önce: aynı örneklemde hasar artışı `ChampionStrike` üretirse MF LED iki kez
            // (summoner görevi + kılıç) binmesin diye `last_miss_fortune_ability_led` güncel kalsın.
            self.detect_summoner_casts(json, summoner_spell_doc, &mut out);
            self.detect_champion_strike(json, &mut out);
            self.last_cd = cds;
        }

        self.last_mp = current_mp;
        self.first_sample = true;
        push_hp_mana_threshold_events(self, hp_pct, mp_pct, &mut out);
        // Aynı örneklemde yetenek veya büyücü + şampiyona isabet birlikteyse MF LED iki kez üst üste biniyordu
        // (kısa SOLID/FLASH + kılıç). Miss Fortune iken bu tick’te isabet olayını düşür.
        if active_player_is_miss_fortune(json)
            && out.iter().any(|e| {
                matches!(e, GameplayEvent::AbilityCast { .. })
                    || matches!(
                        e,
                        GameplayEvent::SummonerCast {
                            miss_fortune_ability_leds: true,
                            ..
                        }
                    )
            })
        {
            out.retain(|e| !matches!(e, GameplayEvent::ChampionStrike));
        }
        out
    }

    fn detect_recall_snapshot_edges(&mut self, json: &Value, out: &mut Vec<GameplayEvent>) {
        let now_act = shallow_recalling_active(json);
        if now_act && !self.recall_flag_prev {
            self.try_emit_recall(out);
        }
        self.recall_flag_prev = now_act;
    }

    fn detect_ability_casts(
        &mut self,
        json: &Value,
        levels: [u64; 4],
        cds: [f64; 4],
        current_mp: f64,
        r_from_events: bool,
        out: &mut Vec<GameplayEvent>,
    ) {
        let resource_type = json["activePlayer"]["championStats"]["resourceType"]
            .as_str()
            .unwrap_or("");
        let use_mana_drop_hints = resource_type.eq_ignore_ascii_case("mana");

        let mana_lost = (self.last_mp - current_mp).max(0.0);
        let cds_flaky = abilities_cds_unreliable(&levels, &cds);
        // Bazı istemcilerde CD alanı yok sayılırken `ability_cooldown` yine de küçük çöp >0 okuyabiliyor →
        // WujuStyle varken mana yolunu her zaman kullan (Swiftplay / Yi E).
        let yi_mana_path = use_mana_drop_hints
            && is_master_yi_for_mana_infer(json)
            && (cds_flaky || has_wuju_style_e(json));
        let yi_mana_for_infer = if yi_mana_path {
            let now_t = Instant::now();
            let reset_window = self
                .yi_mana_acc_since
                .map(|t| now_t.duration_since(t) > YI_MANA_ACC_WINDOW)
                .unwrap_or(true);
            if reset_window {
                self.yi_mana_acc_since = Some(now_t);
                self.yi_mana_acc = mana_lost;
            } else {
                self.yi_mana_acc += mana_lost;
            }
            self.yi_mana_acc
        } else {
            self.yi_mana_acc = 0.0;
            self.yi_mana_acc_since = None;
            mana_lost
        };
        let yi_mana_pick = if yi_mana_path {
            yi_infer_mana_spell_slot(yi_mana_for_infer, &levels)
                .or_else(|| yi_wuju_e_mana_fallback(yi_mana_for_infer, &levels))
        } else {
            None
        };

        // Miss Fortune: aynı poll’da Q/W/E birden `fire` → aday listesi; `mf_pick_best_qwe_candidate` yalnızca net tek kazanan varsa seçer.
        let mf_r_cd_tick = active_player_is_miss_fortune(json)
            && levels[3] > 0
            && self.last_cd[3] <= MF_R_CD_PREV_READY_MAX
            && (cds[3] - self.last_cd[3]) >= MF_R_CD_DELTA_MIN;
        let mut mf_qwe_cands: Vec<(usize, f64, bool)> = Vec::new();
        let mut mf_qwe_clear_for_r = mf_r_cd_tick;

        for i in 0..4 {
            if levels[i] == 0 {
                self.last_cd[i] = cds[i];
                continue;
            }

            let prev = self.last_cd[i];
            let now = cds[i];

            let edge_ready_to_cd = prev <= CD_EPS && now > CD_EPS;
            let spike_generic = prev <= CD_SPIKE_PREV_MAX
                && (now - prev) >= CD_SPIKE_DELTA_MIN
                && now >= CD_SPIKE_NOW_MIN;
            let spike_qwe = i <= 2
                && prev <= QWE_SPIKE_PREV_MAX
                && (now - prev) >= QWE_SPIKE_DELTA_MIN
                && now >= QWE_SPIKE_NOW_MIN;
            let spike_mf_double_up = active_player_is_miss_fortune(json)
                && i == 0
                && prev <= QWE_SPIKE_PREV_MAX
                && (now - prev) >= MF_Q_SPIKE_DELTA_MIN
                && now >= MF_Q_SPIKE_NOW_MIN;

            let mut fire =
                edge_ready_to_cd || spike_generic || spike_qwe || spike_mf_double_up;

            if i <= 2 && levels[i] > 0 && use_mana_drop_hints && !yi_mana_path {
                let mana_min = if i == 2 {
                    QWE_MANA_DROP_MIN_E_SLOT
                } else {
                    QWE_MANA_DROP_MIN
                };
                let others_ok = if active_player_is_miss_fortune(json) {
                    other_slots_stable_for_mf_qwe(i, &self.last_cd, &cds)
                } else {
                    other_slots_stable_for_qwe(i, &self.last_cd, &cds)
                };
                let qwe_mana_hint = prev <= CD_EPS * 1.5
                    && now <= QWE_MANA_CD_NOW_MAX
                    && mana_lost >= mana_min
                    && mana_lost <= QWE_MANA_DROP_MAX
                    && others_ok;
                // MF R ~100 mana: aynı tick’te E (yüksek mana) ipucu R sanılıyordu.
                let mf_mana_looks_like_r = active_player_is_miss_fortune(json)
                    && mana_lost >= MF_MISS_FORTUNE_R_MANA_DROP_MIN;
                fire |= qwe_mana_hint && !mf_mana_looks_like_r;
            }

            if i == 3 && levels[3] > 0 {
                let pr = self.last_cd[3];
                let nr = cds[3];
                let r_mana_floor = if active_player_is_miss_fortune(json) {
                    MF_MISS_FORTUNE_R_MANA_DROP_MIN
                } else {
                    R_MANA_DROP_MIN
                };
                if use_mana_drop_hints
                    && pr <= CD_EPS
                    && (self.last_mp - current_mp) >= r_mana_floor
                {
                    fire = true;
                }
                // MF: yeni Events her tick’te; R sıfırdayken küçük gürültü `nr> eps` ulti sanıyor → QWE adayları silinirdi.
                let r_ev_hint = if active_player_is_miss_fortune(json) {
                    r_from_events && (nr - pr) >= MF_R_CD_DELTA_MIN
                } else {
                    r_from_events
                };
                fire |= r_ev_hint;
                fire |= mf_r_cd_tick;
            }

            if let Some(only) = yi_mana_pick {
                let mana_fire = only == i && yi_mana_for_infer >= 4.0;
                // WujuStyle (E) toggle çoğu tick’te mana kümesi oluşturmaz; CD sıçraması sıfırlanmasın.
                fire = mana_fire || fire;
            }

            // MF: ~R mana düşümünde E sıçraması API gecikmesinde R’den önce geliyor; yalnızca gerçek hazır→CD kenarı.
            if active_player_is_miss_fortune(json)
                && i == 2
                && use_mana_drop_hints
                && !yi_mana_path
                && mana_lost >= MF_MISS_FORTUNE_R_MANA_DROP_MIN
                && !edge_ready_to_cd
            {
                fire = false;
            }

            if fire {
                if active_player_is_miss_fortune(json) && i == 3 {
                    // R `can_emit` false olsa da QWE kazananı basılmasın (debounce + E mana-ipucu).
                    mf_qwe_clear_for_r = true;
                }
                if active_player_is_miss_fortune(json) && i <= 2 {
                    mf_qwe_cands.push((i, now - prev, edge_ready_to_cd));
                } else {
                    let now_t = Instant::now();
                    let can_emit = self.last_ability_led[i]
                        .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
                        .unwrap_or(true);
                    if can_emit {
                        self.last_ability_led[i] = Some(now_t);
                        out.push(GameplayEvent::AbilityCast {
                            slot: AbilitySlot::from_index(i).unwrap(),
                            miss_fortune_ability_leds: active_player_is_miss_fortune(json),
                        });
                        if active_player_is_miss_fortune(json) {
                            self.last_miss_fortune_ability_led = Some(now_t);
                        }
                        if yi_mana_pick == Some(i) {
                            self.yi_mana_acc = 0.0;
                            self.yi_mana_acc_since = None;
                        }
                    }
                }
            }
        }

        if mf_qwe_clear_for_r {
            mf_qwe_cands.clear();
        }
        let mf_qwe_same_tick_fire_count = mf_qwe_cands.len().min(255) as u8;

        let mf_qwe_winner: Option<(usize, f64, bool)> =
            if active_player_is_miss_fortune(json) && !mf_qwe_cands.is_empty() {
                mf_pick_best_qwe_candidate(
                    &mf_qwe_cands,
                    mana_lost,
                    use_mana_drop_hints && !yi_mana_path,
                )
            } else {
                None
            };

        if uncertain_ability_log_enabled()
            && active_player_is_miss_fortune(json)
            && mf_qwe_same_tick_fire_count > 1
        {
            match mf_qwe_winner {
                Some((wi, wd, we)) => {
                    let slot_ch = ['Q', 'W', 'E'][wi];
                    println!(
                        "[ABILITY-UNCERTAIN] MF: aynı poll’da {} QWE adayı → seçilen={} (ΔCD={:.3}, hazır→CD kenarı={})",
                        mf_qwe_same_tick_fire_count, slot_ch, wd, we
                    );
                }
                None => println!(
                    "[ABILITY-UNCERTAIN] MF: aynı poll’da {} QWE adayı → seçim yok (eşikler eşit, varsayılan yok)",
                    mf_qwe_same_tick_fire_count
                ),
            }
        }

        if let Some((wi, _, _)) = mf_qwe_winner {
            let now_t = Instant::now();
            let can_emit = self.last_ability_led[wi]
                .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
                .unwrap_or(true);
            if can_emit {
                self.last_ability_led[wi] = Some(now_t);
                out.push(GameplayEvent::AbilityCast {
                    slot: AbilitySlot::from_index(wi).unwrap(),
                    miss_fortune_ability_leds: true,
                });
                self.last_miss_fortune_ability_led = Some(now_t);
                if yi_mana_pick == Some(wi) {
                    self.yi_mana_acc = 0.0;
                    self.yi_mana_acc_since = None;
                }
            }
        }
    }

    /// Yi WujuStyle (E): toggle bazen CD/mana ipucu göstermez — `abilities.E` JSON özeti değişince tetikle.
    fn detect_yi_wuju_e_fingerprint(
        &mut self,
        json: &Value,
        levels: [u64; 4],
        out: &mut Vec<GameplayEvent>,
    ) {
        if levels[2] == 0 {
            return;
        }
        if !is_master_yi_for_mana_infer(json) {
            return;
        }
        if !has_wuju_style_e(json) && !has_alpha_strike_q(json) {
            return;
        }
        let fp = json_subtree_fp(json, &["activePlayer", "abilities", "E"]);
        if fp == 0 {
            return;
        }
        if !self.yi_e_fp_initialized {
            self.last_yi_e_fingerprint = fp;
            self.yi_e_fp_initialized = true;
            return;
        }
        if fp == self.last_yi_e_fingerprint {
            return;
        }
        self.last_yi_e_fingerprint = fp;
        let now_t = Instant::now();
        let can_emit = self.last_ability_led[2]
            .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
            .unwrap_or(true);
        if !can_emit {
            return;
        }
        self.last_ability_led[2] = Some(now_t);
        let mf_led = active_player_is_miss_fortune(json);
        out.push(GameplayEvent::AbilityCast {
            slot: AbilitySlot::E,
            miss_fortune_ability_leds: mf_led,
        });
        if mf_led {
            self.last_miss_fortune_ability_led = Some(now_t);
        }
    }

    /// Büyücü D/F: kalan CD artışı (Flash ~300 sn; yeteneklerle aynı spike eşikleri).
    fn detect_summoner_casts(
        &mut self,
        json: &Value,
        summoner_spell_doc: Option<&Value>,
        out: &mut Vec<GameplayEvent>,
    ) {
        let cur = read_summoner_spell_cds(json, summoner_spell_doc);
        let mf_led = active_player_is_miss_fortune(json);

        for i in 0..2 {
            let prev = self.last_sum_cd[i];
            let now = cur[i];
            let edge_ready_to_cd = prev <= CD_EPS && now > CD_EPS;
            let spike_generic = prev <= CD_SPIKE_PREV_MAX
                && (now - prev) >= CD_SPIKE_DELTA_MIN
                && now >= CD_SPIKE_NOW_MIN;
            let fire = edge_ready_to_cd || spike_generic;
            if !fire {
                continue;
            }
            let now_t = Instant::now();
            let can_emit = self.last_summoner_led[i]
                .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
                .unwrap_or(true);
            if !can_emit {
                continue;
            }
            self.last_summoner_led[i] = Some(now_t);
            out.push(GameplayEvent::SummonerCast {
                slot: SummonerSlot::from_index(i).unwrap(),
                miss_fortune_ability_leds: mf_led,
            });
            if mf_led {
                self.last_miss_fortune_ability_led = Some(now_t);
            }
        }
        self.last_sum_cd = cur;
    }

    /// `physicalDamageDealt*` artışı; API’de alan yoksa veya aynı tick’te yetenek varsa (çağıran dışarıda) çağrılmaz.
    fn detect_basic_attack_damage(&mut self, json: &Value, out: &mut Vec<GameplayEvent>) {
        let stats = match json
            .get("activePlayer")
            .and_then(|p| p.get("championStats"))
        {
            Some(s) => s,
            None => return,
        };
        let Some(cur) = max_physical_damage_stats(stats) else {
            return;
        };

        let prev = match self.last_physical_damage {
            None => {
                self.last_physical_damage = Some(cur);
                return;
            }
            Some(p) => p,
        };

        if cur < prev {
            self.last_physical_damage = Some(cur);
            return;
        }

        let delta = cur - prev;
        self.last_physical_damage = Some(cur);

        if delta < AA_DAMAGE_DELTA_MIN || delta > AA_DAMAGE_DELTA_MAX {
            return;
        }

        if let Some(t) = self.last_basic_attack_led {
            if t.elapsed() < AA_DEBOUNCE {
                return;
            }
        }
        self.last_basic_attack_led = Some(Instant::now());
        out.push(GameplayEvent::BasicAttack);
    }

    /// Şampiyona toplam hasar (fizik+büyü+gerçek) arttı → kılıç efekti.
    fn detect_champion_strike(&mut self, json: &Value, out: &mut Vec<GameplayEvent>) {
        if active_player_is_miss_fortune(json) {
            if let Some(t) = self.last_miss_fortune_ability_led {
                if Instant::now().duration_since(t) < MF_STRIKE_SUPPRESS_AFTER_ABILITY {
                    return;
                }
            }
        }
        let stats = match json
            .get("activePlayer")
            .and_then(|p| p.get("championStats"))
        {
            Some(s) => s,
            None => return,
        };

        if let Some(cur) = total_damage_to_champions(stats) {
            let prev = match self.last_damage_to_champions {
                None => {
                    self.last_damage_to_champions = Some(cur);
                    return;
                }
                Some(p) => p,
            };
            if cur < prev {
                self.last_damage_to_champions = Some(cur);
                return;
            }
            let delta = cur - prev;
            self.last_damage_to_champions = Some(cur);
            if delta < STRIKE_DELTA_MIN || delta > STRIKE_DELTA_MAX {
                return;
            }
            if let Some(t) = self.last_champion_strike_led {
                if t.elapsed() < STRIKE_DEBOUNCE {
                    return;
                }
            }
            self.last_champion_strike_led = Some(Instant::now());
            out.push(GameplayEvent::ChampionStrike);
            return;
        }

        if !strike_total_dealt_env() {
            return;
        }
        let Some(cur) = total_all_damage_dealt(stats) else {
            return;
        };
        let prev = match self.last_total_damage_dealt {
            None => {
                self.last_total_damage_dealt = Some(cur);
                return;
            }
            Some(p) => p,
        };
        if cur < prev {
            self.last_total_damage_dealt = Some(cur);
            return;
        }
        let delta = cur - prev;
        self.last_total_damage_dealt = Some(cur);
        if delta < STRIKE_TOTAL_DEALT_DELTA_MIN || delta > STRIKE_DELTA_MAX {
            return;
        }
        if let Some(t) = self.last_champion_strike_led {
            if t.elapsed() < STRIKE_DEBOUNCE {
                return;
            }
        }
        self.last_champion_strike_led = Some(Instant::now());
        out.push(GameplayEvent::ChampionStrike);
    }
}

/// Recall olayları + R ipucu: `prev_cursor`’dan büyük tüm kayıtlar recall için taranır; `last_event_id` listenin global max EventID’sine çıkarılır.
fn process_event_feed_for_r_and_recall(
    json: &Value,
    machine: &mut GameMachine,
    levels: &[u64; 4],
    cds: &[f64; 4],
    out: &mut Vec<GameplayEvent>,
) -> bool {
    let Some(events) = json.get("events").and_then(|e| e.get("Events")).and_then(|v| v.as_array())
    else {
        return false;
    };
    if events.is_empty() {
        return false;
    }
    let max_id = events
        .iter()
        .filter_map(|e| e.get("EventID").and_then(|v| v.as_i64()))
        .max()
        .unwrap_or(-1);
    if !machine.events_bootstrapped {
        machine.events_bootstrapped = true;
        if max_id >= 0 {
            machine.last_event_id = machine.last_event_id.max(max_id);
        }
        return false;
    }
    let prev_cursor = machine.last_event_id;
    for ev in events {
        let id = match ev.get("EventID").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => continue,
        };
        if id <= prev_cursor {
            continue;
        }
        if recall_game_event_maybe_local(ev, json) {
            machine.try_emit_recall(out);
        }
    }
    let last_id = events
        .last()
        .and_then(|e| e.get("EventID").and_then(|v| v.as_i64()))
        .unwrap_or(-1);
    let mut r_hint = false;
    if last_id > prev_cursor {
        let pr = machine.last_cd[3];
        let nr = cds[3];
        r_hint = levels[3] > 0 && pr <= CD_EPS && nr > CD_EPS;
    }
    if max_id > machine.last_event_id {
        machine.last_event_id = max_id;
    }
    r_hint
}

#[inline]
fn event_name_hints_recall_start(ev: &Value) -> bool {
    let Some(n) = ev.get("EventName").and_then(|v| v.as_str()) else {
        return false;
    };
    let l = n.to_ascii_lowercase();
    if l.contains("cancel") || l.contains("interrupt") || l.contains("stopped") {
        return false;
    }
    l.contains("recall")
        || l.contains("teleporthome")
        || l.contains("teleport_home")
        || l.contains("return_to_base")
        || l.contains("backing")
}

/// Bazı patch’lerde recall sadece `EventName` dışında (örn. hamename / spell kimliği) görünür.
fn event_feed_object_hints_recall(ev: &Value) -> bool {
    if ev
        .get("EventName")
        .and_then(|v| v.as_str())
        .is_some_and(|n| {
            let l = n.to_ascii_lowercase();
            l.contains("cancel") || l.contains("interrupt")
        })
    {
        return false;
    }
    if event_name_hints_recall_start(ev) {
        return true;
    }
    let Ok(s) = serde_json::to_string(ev) else {
        return false;
    };
    let l = s.to_ascii_lowercase();
    if l.contains("recallcancel") || l.contains("cancel_recall") {
        return false;
    }
    l.contains("\"recall\"")
        || l.contains("summonertimebacktobase")
        || l.contains("timebacktobase")
        || (l.contains("teleporthome") && !l.contains("gate"))
}

fn lowercase_json_truthy_kv(hay: &str, key_lower: &str) -> bool {
    // `hay` küçük harf; camelCase anahtarlar da küçük harfe düşürülmüş kesitte aranır.
    if !hay.contains(key_lower) {
        return false;
    }
    hay.contains(&format!("\"{key_lower}\":true"))
        || hay.contains(&format!("\"{key_lower}\": true"))
}

/// `activePlayer` + eşleşen `allPlayers` satırı — yanlışlıkla takım arkadaşının recall’ını yakalamayı azaltır.
fn focal_player_recall_snapshot_lc(json: &Value) -> String {
    let mut parts: Vec<u8> = Vec::with_capacity(24_576);
    if let Some(ap) = json.get("activePlayer") {
        if let Ok(mut s) = serde_json::to_string(ap) {
            s.make_ascii_lowercase();
            parts.extend_from_slice(s.as_bytes());
        }
    }
    if let (Some(rows), Some(ap)) = (
        json.get("allPlayers").and_then(|p| p.as_array()),
        json.get("activePlayer"),
    ) {
        for row in rows {
            if live_player_row_matches_active(row, ap) {
                if let Ok(mut s) = serde_json::to_string(row) {
                    s.make_ascii_lowercase();
                    parts.extend_from_slice(s.as_bytes());
                }
                break;
            }
        }
    }
    String::from_utf8_lossy(&parts).into_owned()
}

fn snapshot_hints_recalling_active(lc: &str) -> bool {
    lowercase_json_truthy_kv(lc, "isrecalling")
        || lowercase_json_truthy_kv(lc, "recalling")
        || lowercase_json_truthy_kv(lc, "isbacking")
}

fn event_actor_champion_name(ev: &Value) -> Option<String> {
    for k in [
        "ChampionName",
        "championName",
        "CasterName",
        "ActorName",
        "SourceName",
    ] {
        if let Some(s) = ev.get(k).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() && t.ne("-") {
                return Some(t.to_string());
            }
        }
    }
    None
}

fn serialized_event_maybe_has_active_aliases(ev: &Value, aliases: &[String]) -> bool {
    let Ok(s) = serde_json::to_string(ev) else {
        return false;
    };
    aliases.iter().any(|a| !a.is_empty() && s.contains(a.as_str()))
}

fn active_aliases_for_match(json: &Value) -> Vec<String> {
    let mut raw: Vec<&str> = Vec::new();
    if let Some(ap) = json.get("activePlayer") {
        for k in ["summonerName", "riotId", "riotIdGameName"] {
            if let Some(s) = ap.get(k).and_then(|v| v.as_str()) {
                if !s.trim().is_empty() {
                    raw.push(s.trim());
                }
            }
        }
    }
    if let Some(n) = active_player_champion_name(json) {
        if !n.trim().is_empty() {
            raw.push(n.trim());
        }
    }
    let mut seen = Vec::new();
    for s in raw {
        if seen.iter().all(|existing| *existing != s) {
            seen.push(s.to_string());
            if let Some(short) = s.split_once('#').map(|x| x.0.trim()) {
                if !short.is_empty() && seen.iter().all(|e| e.as_str() != short) {
                    seen.push(short.to_string());
                }
            }
        }
    }
    seen
}

fn recall_game_event_maybe_local(ev: &Value, json: &Value) -> bool {
    if !event_feed_object_hints_recall(ev) {
        return false;
    }
    if let (Some(actor), Some(me)) = (event_actor_champion_name(ev), active_player_champion_name(json)) {
        if actor.trim().eq_ignore_ascii_case(me.trim()) {
            return true;
        }
        // Yerelleştirilmiş `championName` (örn. TR) ile etkinlikteki isim sık uyumsuz; summoner’a düş.
    }
    let aliases = active_aliases_for_match(json);
    if !aliases.is_empty() {
        if serialized_event_maybe_has_active_aliases(ev, &aliases) {
            return true;
        }
        return ev.as_object().map(|m| m.len()).unwrap_or(99) <= 5;
    }
    ev.as_object().map(|m| m.len()).unwrap_or(99) <= 8
}

fn shallow_recalling_active(json: &Value) -> bool {
    let snap_lc = focal_player_recall_snapshot_lc(json);
    if snapshot_hints_recalling_active(&snap_lc) {
        return true;
    }
    if let Some(ap) = json.get("activePlayer") {
        if subtree_has_truthy_recall_flag(ap, 0, 14) {
            return true;
        }
    }
    let Some(pl) = json.get("allPlayers").and_then(|p| p.as_array()) else {
        return false;
    };
    let Some(ap) = json.get("activePlayer") else {
        return false;
    };
    for row in pl {
        if live_player_row_matches_active(row, ap) && subtree_has_truthy_recall_flag(row, 0, 14) {
            return true;
        }
    }
    false
}

fn subtree_has_truthy_recall_flag(v: &Value, depth: u8, max_depth: u8) -> bool {
    if depth > max_depth {
        return false;
    }
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                let kl = k.to_ascii_lowercase();
                if kl.contains("recall")
                    || kl.contains("teleporthome")
                    || kl.contains("backing")
                    || kl.contains("backtobase")
                    || kl.contains("timebacktobase")
                    || kl.contains("isbacking")
                    || kl.contains("isrecalling")
                {
                    if recall_signal_truthy(child) {
                        return true;
                    }
                }
                match child {
                    Value::Object(_) | Value::Array(_) => {
                        if subtree_has_truthy_recall_flag(child, depth + 1, max_depth) {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        Value::Array(a) => a
            .iter()
            .any(|x| subtree_has_truthy_recall_flag(x, depth + 1, max_depth)),
        _ => false,
    }
}

fn recall_signal_truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.is_finite() => x.abs() >= 1.0,
            _ => false,
        },
        Value::String(s) => {
            let l = s.to_ascii_lowercase();
            !(l.is_empty())
                && (matches!(l.as_str(), "true" | "1" | "yes" | "casting" | "channeling")
                    || l.contains("recall"))
        }
        _ => false,
    }
}

fn live_player_row_matches_active(pl: &Value, ap: &Value) -> bool {
    let me_keys = [
        ap.get("riotIdGameName").and_then(|v| v.as_str()),
        ap.get("summonerName").and_then(|v| v.as_str()),
        ap.get("riotId").and_then(|v| v.as_str()),
    ];
    let pl_keys = [
        pl.get("riotIdGameName").and_then(|v| v.as_str()),
        pl.get("summonerName").and_then(|v| v.as_str()),
        pl.get("riotId").and_then(|v| v.as_str()),
    ];
    for mk in me_keys.iter().flatten() {
        for pk in pl_keys.iter().flatten() {
            if mk == pk {
                return true;
            }
        }
    }
    false
}

fn active_player_champion_name<'a>(json: &'a Value) -> Option<&'a str> {
    let ap = json.get("activePlayer")?;
    if let Some(n) = ap.get("championName").and_then(|v| v.as_str()) {
        if !n.trim().is_empty() {
            return Some(n);
        }
    }
    let arr = json.get("allPlayers")?.as_array()?;
    for pl in arr {
        if live_player_row_matches_active(pl, ap) {
            return pl.get("championName").and_then(|c| c.as_str());
        }
    }
    None
}

/// Live Client `championName` boş olabildiği için yetenek `id` ile de doğrulanır.
fn active_player_is_miss_fortune(json: &Value) -> bool {
    if let Some(n) = active_player_champion_name(json) {
        if is_miss_fortune_champion_name(n) {
            return true;
        }
    }
    abilities_suggest_miss_fortune(json)
}

fn is_miss_fortune_champion_name(name: &str) -> bool {
    let t = name.trim().to_ascii_lowercase();
    t == "miss fortune"
        || t == "missfortune"
        || t.contains("miss fortune")
        || t.contains("missfortune")
        // Bazı yerelleştirmeler / kısaltmalar
        || (t.contains("miss") && t.contains("fortune"))
}

const MF_ABILITY_IDS: [&str; 6] = [
    "MissFortuneRicochetShot",
    "MissFortuneDoubleUp",
    "MissFortuneViciousStrikes",
    "MissFortuneImpureShots",
    "MissFortuneScatterShot",
    "MissFortuneBulletTime",
];

fn abilities_suggest_miss_fortune(json: &Value) -> bool {
    for key in ABILITY_KEYS {
        let Some(id) = ability_block(json, key)
            .and_then(|b| b.get("id"))
            .and_then(|v| v.as_str())
        else {
            continue;
        };
        if MF_ABILITY_IDS
            .iter()
            .any(|m| id.eq_ignore_ascii_case(m))
        {
            return true;
        }
    }
    false
}

fn ability_block<'a>(json: &'a Value, slot: &str) -> Option<&'a Value> {
    let m = json.get("activePlayer")?.get("abilities")?.as_object()?;
    m.get(slot).or_else(|| m.get(&slot.to_ascii_lowercase()))
}

fn has_alpha_strike_q(json: &Value) -> bool {
    ability_block(json, "Q")
        .and_then(|q| q.get("id"))
        .and_then(|v| v.as_str())
        .is_some_and(|id| id.eq_ignore_ascii_case("AlphaStrike"))
}

fn is_master_yi(json: &Value) -> bool {
    let Some(name) = active_player_champion_name(json) else {
        return false;
    };
    let t = name.trim().to_ascii_lowercase();
    t == "master yi"
        || t == "masteryi"
        || t.contains("master yi")
        // Locale (örn. Türkçe "Usta Yi", İspanyolca "Maestro Yi")
        || t.contains("usta yi")
        || t.contains("maestro yi")
}

fn has_wuju_style_e(json: &Value) -> bool {
    json.get("activePlayer")
        .and_then(|p| p.get("abilities"))
        .and_then(|a| a.get("E"))
        .and_then(|e| e.get("id"))
        .and_then(|v| v.as_str())
        .is_some_and(|id| id.eq_ignore_ascii_case("WujuStyle"))
}

/// Swiftplay’de `championName` boş olabiliyor; E `id` / Q AlphaStrike ile Yi doğrulanır.
fn is_master_yi_for_mana_infer(json: &Value) -> bool {
    is_master_yi(json) || has_wuju_style_e(json) || has_alpha_strike_q(json)
}

/// `abilities` içinde CD alanı yoksa tüm okunan CD’ler 0 kalır (Swiftplay vb.).
fn abilities_cds_unreliable(levels: &[u64; 4], cds: &[f64; 4]) -> bool {
    let mut any_leveled = false;
    for i in 0..4 {
        if levels[i] == 0 {
            continue;
        }
        any_leveled = true;
        if cds[i] > 0.02 {
            return false;
        }
    }
    any_leveled
}

fn yi_q_mana_cost(level: u64) -> Option<f64> {
    if level == 0 {
        return None;
    }
    let idx = (level as usize).saturating_sub(1).min(4);
    Some([50_f64, 55., 60., 65., 70.][idx])
}

/// Küçük öncelik = daha önce seçilir (50 mana: E > W; Q1 seviyesinde Q > E > W).
fn yi_slot_tie_priority(slot: usize, levels: &[u64; 4], mana_lost: f64) -> i32 {
    let near50 = (mana_lost - 50.0).abs() <= 14.0;
    if levels[0] == 1 && near50 {
        return match slot {
            0 => 0,
            2 => 1,
            1 => 2,
            _ => 9,
        };
    }
    if near50 {
        return match slot {
            2 => 0,
            1 => 1,
            0 => 2,
            3 => 3,
            _ => 9,
        };
    }
    match slot {
        0 => 0,
        2 => 1,
        1 => 2,
        3 => 3,
        _ => 9,
    }
}

/// CD okunamadığında Master Yi için tek yetenek: mana düşümü + bilinen maliyetler.
fn yi_infer_mana_spell_slot(mana_lost: f64, levels: &[u64; 4]) -> Option<usize> {
    if mana_lost < 4.0 {
        return None;
    }
    #[derive(Clone, Copy)]
    struct Hit {
        slot: usize,
        cost: f64,
    }
    let mut hits: Vec<Hit> = Vec::new();
    if levels[3] > 0 {
        let c = 100.0;
        if (mana_lost - c).abs() <= 12.0 {
            hits.push(Hit { slot: 3, cost: c });
        }
    }
    if let Some(c) = yi_q_mana_cost(levels[0]) {
        let tol = if levels[0] == 1 { 7.0 } else { 4.0 };
        if (mana_lost - c).abs() <= tol {
            hits.push(Hit { slot: 0, cost: c });
        }
    }
    if levels[1] > 0 && (mana_lost - 50.0).abs() <= 14.0 {
        hits.push(Hit { slot: 1, cost: 50.0 });
    }
    if levels[2] > 0 && (mana_lost - 50.0).abs() <= 14.0 {
        hits.push(Hit { slot: 2, cost: 50.0 });
    }
    if hits.is_empty() {
        return None;
    }
    hits.sort_by(|a, b| {
        let da = (mana_lost - a.cost).abs();
        let db = (mana_lost - b.cost).abs();
        da.partial_cmp(&db)
            .unwrap()
            .then_with(|| {
                yi_slot_tie_priority(a.slot, levels, mana_lost)
                    .cmp(&yi_slot_tie_priority(b.slot, levels, mana_lost))
            })
    });
    Some(hits[0].slot)
}

/// `yi_infer` boş dönerse: ~50 mana kümeleri (W/E); R ve yüksek seviye Q ile çakışmayı elem.
fn yi_wuju_e_mana_fallback(mana: f64, levels: &[u64; 4]) -> Option<usize> {
    if levels[2] == 0 {
        return None;
    }
    if mana < 24.0 || mana > 72.0 {
        return None;
    }
    if levels[3] > 0 && (mana - 100.0).abs() <= 22.0 {
        return None;
    }
    if let Some(qc) = yi_q_mana_cost(levels[0]) {
        if levels[0] >= 2 && (mana - qc).abs() <= 8.0 {
            return None;
        }
    }
    Some(2)
}

fn other_slots_stable_for_qwe(slot: usize, last_cd: &[f64; 4], cds: &[f64; 4]) -> bool {
    let eps = OTHER_SLOT_CD_STABLE_EPS;
    match slot {
        0 => slot_cd_not_spiking(1, last_cd, cds, eps)
            && slot_cd_not_spiking(2, last_cd, cds, eps)
            && slot_cd_not_spiking(3, last_cd, cds, eps),
        1 => slot_cd_not_spiking(0, last_cd, cds, eps)
            && slot_cd_not_spiking(2, last_cd, cds, eps)
            && slot_cd_not_spiking(3, last_cd, cds, eps),
        2 => slot_cd_not_spiking(0, last_cd, cds, eps)
            && slot_cd_not_spiking(1, last_cd, cds, eps)
            && slot_cd_not_spiking(3, last_cd, cds, eps),
        _ => false,
    }
}

#[inline]
fn slot_cd_not_spiking(i: usize, last_cd: &[f64; 4], cds: &[f64; 4], eps: f64) -> bool {
    cds[i] <= last_cd[i] + eps
}

/// MF: R sıfır-civarı gürültüsü `slot_cd_not_spiking(3,…)` ile Q mana ipucunu kırıyordu (`0→~0.15`). Ult sıçraması `Δ≥MF_R_CD_DELTA_MIN` ise hâlâ “stabile” değildir.
fn slot_r_neighbor_stable_for_mf_qwe(last_cd: &[f64; 4], cds: &[f64; 4]) -> bool {
    let d = cds[3] - last_cd[3];
    d < MF_R_CD_DELTA_MIN || slot_cd_not_spiking(3, last_cd, cds, OTHER_SLOT_CD_STABLE_EPS)
}

fn other_slots_stable_for_mf_qwe(slot: usize, last_cd: &[f64; 4], cds: &[f64; 4]) -> bool {
    let eps = OTHER_SLOT_CD_STABLE_EPS;
    match slot {
        0 => slot_cd_not_spiking(1, last_cd, cds, eps)
            && slot_cd_not_spiking(2, last_cd, cds, eps)
            && slot_r_neighbor_stable_for_mf_qwe(last_cd, cds),
        1 => slot_cd_not_spiking(0, last_cd, cds, eps)
            && slot_cd_not_spiking(2, last_cd, cds, eps)
            && slot_r_neighbor_stable_for_mf_qwe(last_cd, cds),
        2 => slot_cd_not_spiking(0, last_cd, cds, eps)
            && slot_cd_not_spiking(1, last_cd, cds, eps)
            && slot_r_neighbor_stable_for_mf_qwe(last_cd, cds),
        _ => false,
    }
}

/// Oto atış ipucu: Riot bazen yalnızca birini doldurur; varsa en büyük değeri kullan.
fn max_physical_damage_stats(stats: &Value) -> Option<f64> {
    let mut best: Option<f64> = None;
    for k in AA_DAMAGE_STAT_KEYS {
        if let Some(n) = stats.get(k).and_then(json_as_f64) {
            if n.is_finite() && n >= 0.0 {
                best = Some(best.map(|b| b.max(n)).unwrap_or(n));
            }
        }
    }
    best
}

const CHAMPION_STRIKE_STAT_KEYS: [&str; 3] = [
    "physicalDamageDealtToChampions",
    "magicDamageDealtToChampions",
    "trueDamageDealtToChampions",
];

fn total_damage_to_champions(stats: &Value) -> Option<f64> {
    if let Some(n) = stats
        .get("totalDamageDealtToChampions")
        .and_then(json_as_f64)
    {
        if n.is_finite() && n >= 0.0 {
            return Some(n);
        }
    }
    let mut sum = 0.0f64;
    let mut any = false;
    for k in CHAMPION_STRIKE_STAT_KEYS {
        if let Some(n) = stats.get(k).and_then(json_as_f64) {
            if n.is_finite() && n >= 0.0 {
                sum += n;
                any = true;
            }
        }
    }
    if any {
        return Some(sum);
    }
    scan_dealt_to_champions_sum(stats)
}

fn scan_dealt_to_champions_sum(stats: &Value) -> Option<f64> {
    let obj = stats.as_object()?;
    let mut sum = 0.0f64;
    let mut any = false;
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if !kl.contains("champion") || !kl.contains("damage") || !kl.contains("dealt") {
            continue;
        }
        if let Some(n) = json_as_f64(v) {
            if n.is_finite() && n >= 0.0 {
                sum += n;
                any = true;
            }
        }
    }
    any.then_some(sum)
}

const ALL_DEALT_KEYS: [&str; 3] = ["physicalDamageDealt", "magicDamageDealt", "trueDamageDealt"];

fn total_all_damage_dealt(stats: &Value) -> Option<f64> {
    let mut sum = 0.0f64;
    let mut any = false;
    for k in ALL_DEALT_KEYS {
        if let Some(n) = stats.get(k).and_then(json_as_f64) {
            if n.is_finite() && n >= 0.0 {
                sum += n;
                any = true;
            }
        }
    }
    any.then_some(sum)
}

fn strike_total_dealt_env() -> bool {
    std::env::var("ULTI_LIGHT_STRIKE_TOTAL_DEALT")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn read_hp_mp_pct(json: &Value) -> (u8, u8, f64) {
    let stats = &json["activePlayer"]["championStats"];
    let current_hp = stats["currentHealth"].as_f64().unwrap_or(0.0);
    let max_hp = stats["maxHealth"].as_f64().unwrap_or(1.0);
    let hp_pct = ((current_hp / max_hp) * 100.0).clamp(0.0, 100.0) as u8;

    let current_mp = stats["resourceValue"].as_f64().unwrap_or(0.0);
    let max_mp = stats["resourceMax"].as_f64().unwrap_or(1.0);
    let mp_pct = if max_mp > 0.0 {
        ((current_mp / max_mp) * 100.0).clamp(0.0, 100.0) as u8
    } else {
        100
    };

    (hp_pct, mp_pct, current_mp)
}

fn summoner_extra_http_enabled() -> bool {
    !std::env::var("ULTI_LIGHT_SUMMONER_HTTP")
        .map(|v| v == "0" || v.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
}

/// Live Client `playersummonerspells` için sorgu adı (`summonerName` uyumsuzsa `riotId` / `game#tag`).
fn active_player_summoner_query_name(json: &Value) -> Option<String> {
    let ap = json.get("activePlayer")?;
    if let Some(s) = ap.get("summonerName").and_then(|v| v.as_str()) {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(s) = ap.get("riotId").and_then(|v| v.as_str()) {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let game = ap
        .get("riotIdGameName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let tag = ap
        .get("riotIdTagLine")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (game, tag) {
        (Some(g), Some(t)) => Some(format!("{g}#{t}")),
        (Some(g), None) => Some(g.to_string()),
        _ => None,
    }
}

async fn fetch_playersummonerspells(client: &reqwest::Client, game: &Value) -> Option<Value> {
    if !summoner_extra_http_enabled() {
        return None;
    }
    let name = active_player_summoner_query_name(game)?;
    let mut u = url::Url::parse(PLAYER_SUMMONER_SPELLS).ok()?;
    u.query_pairs_mut()
        .append_pair("summonerName", name.as_str());
    let resp = client.get(u.as_str()).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok()
}

#[inline]
fn normalize_summoner_cooldown(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 0.0;
    }
    let x = if raw > 650.0 && raw <= 720_000.0 {
        raw / 1000.0
    } else {
        raw
    };
    x.clamp(0.0, 600.0)
}

#[inline]
fn spell_cd_from_value(spell: &Value) -> f64 {
    normalize_summoner_cooldown(ability_cooldown(spell))
}

fn merge_max_summoner_cds(acc: &mut [f64; 2], b: &[f64; 2]) {
    for i in 0..2 {
        acc[i] = acc[i].max(b[i]);
    }
}

/// Tek düğüm: `[spell, spell]`, `summonerSpells`, `summonerSpellOne`/`Two`, vb.
fn summoner_cds_from_container(container: &Value) -> [f64; 2] {
    let mut out = [0.0f64; 2];

    if let Some(arr) = container.as_array() {
        for (i, spell) in arr.iter().take(2).enumerate() {
            out[i] = spell_cd_from_value(spell);
        }
        return out;
    }

    let Value::Object(_) = container else {
        return out;
    };

    if let Some(arr) = container.get("summonerSpells").and_then(|v| v.as_array()) {
        for (i, spell) in arr.iter().take(2).enumerate() {
            out[i] = spell_cd_from_value(spell);
        }
        if out.iter().any(|&x| x > 0.0) {
            return out;
        }
    }

    if let Some(obj) = container.get("summonerSpells").and_then(|v| v.as_object()) {
        let slot_keys = [
            (
                0usize,
                [
                    "summonerSpellOne",
                    "SummonerSpellOne",
                    "spell1",
                    "spellOne",
                    "spellOneCast",
                ],
            ),
            (
                1usize,
                [
                    "summonerSpellTwo",
                    "SummonerSpellTwo",
                    "spell2",
                    "spellTwo",
                    "spellTwoCast",
                ],
            ),
        ];
        for (i, keys) in slot_keys {
            for k in keys {
                if let Some(sp) = obj.get(k) {
                    out[i] = spell_cd_from_value(sp);
                    break;
                }
            }
        }
        if out.iter().any(|&x| x > 0.0) {
            return out;
        }
    }

    let direct = [
        (
            0usize,
            &["summonerSpellOne", "SummonerSpell1", "summonerSpell1"][..],
        ),
        (
            1usize,
            &["summonerSpellTwo", "SummonerSpell2", "summonerSpell2"][..],
        ),
    ];
    for (i, keys) in direct {
        for k in keys {
            if let Some(sp) = container.get(k) {
                out[i] = spell_cd_from_value(sp);
                break;
            }
        }
    }

    out
}

/// `playersummonerspells` yanıtı: düzen bilinmiyorsa anahtar adında `summoner`/`spell` geçen ilk iki alt nesne.
fn summoner_cds_from_endpoint_doc(doc: &Value) -> [f64; 2] {
    let base = summoner_cds_from_container(doc);
    if base.iter().any(|&x| x > 0.0) {
        return base;
    }
    let Value::Object(map) = doc else {
        return base;
    };
    let mut keys: Vec<String> = map
        .keys()
        .filter(|k| {
            let l = k.to_ascii_lowercase();
            l.contains("summoner") || l.contains("spell")
        })
        .cloned()
        .collect();
    keys.sort();
    let mut cds: Vec<f64> = Vec::new();
    for k in keys {
        if cds.len() >= 2 {
            break;
        }
        if let Some(v) = map.get(&k) {
            cds.push(spell_cd_from_value(v));
        }
    }
    match cds.len() {
        2 => [cds[0], cds[1]],
        1 => [cds[0], 0.0],
        _ => base,
    }
}

/// İlk büyücü = **D**, ikinci = **F**; kaynaklar birleştirilir (`max` per slot).
fn read_summoner_spell_cds(json: &Value, summoner_endpoint: Option<&Value>) -> [f64; 2] {
    let mut out = [0.0f64; 2];

    if let Some(ap) = json.get("activePlayer") {
        merge_max_summoner_cds(&mut out, &summoner_cds_from_container(ap));
    }

    if let (Some(rows), Some(ap)) = (
        json.get("allPlayers").and_then(|p| p.as_array()),
        json.get("activePlayer"),
    ) {
        for row in rows {
            if live_player_row_matches_active(row, ap) {
                merge_max_summoner_cds(&mut out, &summoner_cds_from_container(row));
                break;
            }
        }
    }

    if let Some(doc) = summoner_endpoint {
        merge_max_summoner_cds(&mut out, &summoner_cds_from_endpoint_doc(doc));
    }

    out
}

fn read_ability_levels_cds(json: &Value) -> ([u64; 4], [f64; 4]) {
    let mut levels = [0u64; 4];
    let mut cds = [0.0f64; 4];
    for i in 0..4 {
        if let Some(ab) = ability_ref(json, ABILITY_KEYS[i]) {
            levels[i] = ability_level(ab);
            cds[i] = ability_cooldown(ab);
        }
    }
    (levels, cds)
}

fn push_hp_mana_threshold_events(
    machine: &mut GameMachine,
    hp_pct: u8,
    mp_pct: u8,
    out: &mut Vec<GameplayEvent>,
) {
    let low_hp = low_hp_pct();
    let low_mana = low_mana_pct();
    let hp_recover = low_hp.saturating_add(5);
    let mana_recover = low_mana.saturating_add(5);

    if hp_pct == 0 && !machine.dead {
        machine.dead = true;
        out.push(GameplayEvent::Died);
    } else if hp_pct > 0 && machine.dead {
        machine.dead = false;
    }

    if hp_pct <= low_hp && !machine.hp_low {
        machine.hp_low = true;
        out.push(GameplayEvent::HpLow { pct: hp_pct });
    } else if hp_pct > hp_recover && machine.hp_low {
        machine.hp_low = false;
        out.push(GameplayEvent::HpRecovered { pct: hp_pct });
    }

    if mp_pct <= low_mana && !machine.mana_low {
        machine.mana_low = true;
        out.push(GameplayEvent::ManaLow { pct: mp_pct });
    } else if mp_pct > mana_recover && machine.mana_low {
        machine.mana_low = false;
        out.push(GameplayEvent::ManaRecovered { pct: mp_pct });
    }
}

fn json_as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_i64().map(|i| i as f64))
        .or_else(|| v.as_u64().map(|u| u as f64))
}

fn ability_ref<'a>(json: &'a Value, slot: &str) -> Option<&'a Value> {
    let m = json
        .get("activePlayer")?
        .get("abilities")?
        .as_object()?;
    m.get(slot)
        .or_else(|| m.get(&slot.to_ascii_lowercase()))
}

fn ability_level(ab: &Value) -> u64 {
    if let Some(u) = ab.get("abilityLevel").and_then(|v| v.as_u64()) {
        return u;
    }
    ab.get("abilityLevel")
        .and_then(json_as_f64)
        .map(|x| x.round().clamp(0.0, 6.0) as u64)
        .unwrap_or(0)
}

/// Tüm olası CD alanlarından **kalan süre** için en güvenilir büyük değer.
fn ability_cooldown(ab: &Value) -> f64 {
    let mut best = 0.0f64;
    let explicit = [
        "cooldownRawValue",
        "cooldown",
        "cooldownRemaining",
        "remainingCooldown",
        "timeRemaining",
    ];
    for k in explicit {
        if let Some(n) = ab.get(k).and_then(json_as_f64) {
            if n.is_finite() && n > best {
                best = n;
            }
        }
    }
    if let Some(obj) = ab.as_object() {
        for (k, v) in obj {
            let kl = k.to_ascii_lowercase();
            if kl.contains("cooldown") || kl == "timeremaining" {
                if let Some(n) = json_as_f64(v) {
                    if n.is_finite() && n < 900.0 && n > best {
                        best = n;
                    }
                }
            }
            if let Some(inner) = v.as_object() {
                for (k2, v2) in inner {
                    let k2l = k2.to_ascii_lowercase();
                    if k2l.contains("cool")
                        || k2l.contains("remain")
                        || k2l.contains("timer")
                    {
                        if let Some(n) = json_as_f64(v2) {
                            if n.is_finite() && n < 900.0 && n > best {
                                best = n;
                            }
                        }
                    }
                }
            }
        }
    }
    if best.is_finite() {
        best.max(0.0).min(900.0)
    } else {
        0.0
    }
}

fn low_hp_pct() -> u8 {
    std::env::var("ULTI_LIGHT_LOW_HP_PCT")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= 100)
        .unwrap_or(30)
}

fn low_mana_pct() -> u8 {
    std::env::var("ULTI_LIGHT_LOW_MANA_PCT")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= 100)
        .unwrap_or(25)
}

fn poll_ms() -> u64 {
    std::env::var("ULTI_LIGHT_GAME_POLL_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (8..=250).contains(&n))
        .unwrap_or(50)
}

fn http_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .pool_max_idle_per_host(1)
        .build()
}

pub fn spawn_gameplay_event_feed() -> mpsc::Receiver<GameplayEvent> {
    let (tx, rx) = mpsc::channel(256);
    tokio::spawn(async move {
        let Ok(client) = http_client() else {
            return;
        };
        let mut machine = GameMachine::default();
        let mut interval = tokio::time::interval(Duration::from_millis(poll_ms()));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            let resp = client.get(ALL_GAME_DATA).send().await;
            let json = match resp {
                Ok(r) if r.status().is_success() => match r.json::<Value>().await {
                    Ok(v) => Some(v),
                    Err(_) => None,
                },
                _ => None,
            };

            let Some(ref doc) = json else {
                machine.reset();
                continue;
            };

            let sum_doc = fetch_playersummonerspells(&client, doc).await;
            let events = machine.update(doc, sum_doc.as_ref());
            for ev in events {
                if tx.send(ev).await.is_err() {
                    return;
                }
            }
        }
    });
    rx
}
