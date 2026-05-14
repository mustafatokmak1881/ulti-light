//! LCU champ-select `championId` → konsol için kısa ad.
//! Projede özellikle LED/tema düşündüğünüz id’leri buraya ekleyin; eşleşmeyen id’ler yine rakamla yazar.

/// Tanımlandıysa gösterilecek ada (çoğunlukla dragon veri kümesindeki İngilizce isimler).
#[must_use]
pub fn known_champion_display_name(champion_id: u64) -> Option<&'static str> {
    match champion_id {
        11 => Some("Master Yi"),
        21 => Some("Miss Fortune"),
        _ => None,
    }
}
