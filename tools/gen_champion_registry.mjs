#!/usr/bin/env node
/**
 * Generates champion registry for desktop + ESP from Data Dragon champion.json.
 * Run: node tools/gen_champion_registry.mjs
 */
import fs from "fs";
import path from "path";
import { fileURLToPath } from "url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.join(__dirname, "..");
const JSON_PATH = path.join(__dirname, "champion.json");
const DESKTOP_OUT = path.join(
  ROOT,
  "desktop/src/services/champions/registry_generated.rs",
);
const ESP_OUT = path.join(ROOT, "esp32c3-neopixel/src/champion_registry.rs");

/** Riot keys already handled with legacy 1/2-char wire protocol. */
const LEGACY_KEYS = new Set([
  "MissFortune",
  "MasterYi",
  "Shaco",
  "Lux",
  "Jinx",
  "Ahri",
  "Ezreal",
  "Thresh",
  "Yasuo",
  "Annie",
  "Brand",
  "Ashe",
  "Janna",
  "Veigar",
  "Vayne",
  "Morgana",
  "Zed",
  "Caitlyn",
  "Sona",
  "Karma",
  "Diana",
  "Lulu",
  "Garen",
  "Darius",
  "Jhin",
  "Warwick",
  "Teemo",
  "Anivia",
]);

/** Extra name / ability-id needles beyond riot key lowercase. */
const EXTRA_NEEDLES = {
  MonkeyKing: ["wukong", "monkeyking"],
  Nunu: ["nunu", "willump"],
  NunuWillump: ["nunu", "willump"],
  Renata: ["renata", "renataglasc"],
  RenataGlasc: ["renata", "renataglasc"],
  FiddleSticks: ["fiddlesticks", "fiddle"],
  Fiddlesticks: ["fiddlesticks", "fiddle"],
  AurelionSol: ["aurelionsol", "aurelion"],
  LeeSin: ["leesin"],
  TwistedFate: ["twistedfate", "tf"],
  XinZhao: ["xinzhao"],
  JarvanIV: ["jarvaniv", "jarvan"],
  KogMaw: ["kogmaw", "kog"],
  ChoGath: ["chogath", "chogath"],
  Chogath: ["chogath"],
  Belveth: ["belveth", "bel'veth"],
  BelVeth: ["belveth"],
  RekSai: ["reksai"],
  TahmKench: ["tahmkench", "tahm"],
  VelKoz: ["velkoz"],
  KaiSa: ["kaisa", "kai'sa"],
  Kaisa: ["kaisa"],
  KSante: ["ksante", "k'sante"],
  LeBlanc: ["leblanc"],
  DrMundo: ["drmundo", "mundo"],
  TahmKench: ["tahmkench"],
  MissFortune: ["missfortune", "mf"],
  MasterYi: ["masteryi"],
  Wukong: ["wukong", "monkeyking"],
};

const TAG_HUE = {
  Mage: 270,
  Fighter: 25,
  Tank: 200,
  Assassin: 310,
  Marksman: 38,
  Support: 135,
};

function camelLetters(key) {
  const out = [];
  for (const c of key) {
    if (c >= "A" && c <= "Z") out.push(c);
  }
  return out.length ? out : [key[0].toUpperCase()];
}

function assignCode(key, used) {
  const letters = camelLetters(key);
  const candidates = [];
  if (letters.length >= 2) candidates.push(letters[0] + letters[letters.length - 1]);
  for (let i = 1; i < letters.length; i++) candidates.push(letters[0] + letters[i]);
  for (let i = 0; i < letters.length; i++) {
    for (let j = i + 1; j < letters.length; j++) candidates.push(letters[i] + letters[j]);
  }
  candidates.push(key[0].toUpperCase() + key[key.length - 1].toUpperCase());
  for (let a = 65; a <= 90; a++) {
    for (let b = 65; b <= 90; b++) {
      candidates.push(String.fromCharCode(a) + String.fromCharCode(b));
    }
  }
  for (const raw of candidates) {
    const code = raw.toUpperCase().slice(0, 2);
    if (code.length === 2 && /^[A-Z]{2}$/.test(code) && !used.has(code)) {
      used.add(code);
      return code;
    }
  }
  throw new Error(`no code for ${key}`);
}

function hsvToRgb(h, s, v) {
  const c = v * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = v - c;
  let r1 = 0,
    g1 = 0,
    b1 = 0;
  if (h < 60) [r1, g1, b1] = [c, x, 0];
  else if (h < 120) [r1, g1, b1] = [x, c, 0];
  else if (h < 180) [r1, g1, b1] = [0, c, x];
  else if (h < 240) [r1, g1, b1] = [0, x, c];
  else if (h < 300) [r1, g1, b1] = [x, 0, c];
  else [r1, g1, b1] = [c, 0, x];
  return [
    Math.round((r1 + m) * 255),
    Math.round((g1 + m) * 255),
    Math.round((b1 + m) * 255),
  ];
}

function palettePair(baseHue, hueOff, sat, vHi, vLo) {
  const a = hsvToRgb((baseHue + hueOff) % 360, sat, vHi);
  const b = hsvToRgb((baseHue + hueOff + 18) % 360, sat * 0.65, vLo);
  return [a, b];
}

function genPalette(key, tags) {
  const seed = [...key].reduce((a, c) => a + c.charCodeAt(0), 0);
  const primary = tags.find((t) => TAG_HUE[t]) ?? tags[0] ?? "Fighter";
  const base = (TAG_HUE[primary] ?? 180) + (seed % 40);
  const [q_a, q_b] = palettePair(base, 0, 0.92, 1.0, 0.38);
  const [w_a, w_b] = palettePair(base, 42, 0.75, 0.88, 0.32);
  const [e_a, e_b] = palettePair(base, 85, 0.8, 0.95, 0.35);
  const [r_a, r_b] = palettePair(base, 130, 0.95, 1.0, 0.28);
  return { q_a, q_b, w_a, w_b, e_a, e_b, r_a, r_b };
}

function rgbTuple([r, g, b]) {
  return `(${r.toString().padStart(3)}, ${g.toString().padStart(3)}, ${b.toString().padStart(3)})`;
}

function needlesFor(key) {
  const low = key.toLowerCase();
  const set = new Set([low]);
  for (const n of EXTRA_NEEDLES[key] ?? []) set.add(n.toLowerCase());
  return [...set];
}

function main() {
  const raw = JSON.parse(fs.readFileSync(JSON_PATH, "utf8"));
  const entries = Object.values(raw.data)
    .filter((c) => !LEGACY_KEYS.has(c.id))
    .sort((a, b) => a.id.localeCompare(b.id));

  const used = new Set();
  const champs = entries.map((c) => {
    const code = assignCode(c.id, used);
    const needles = needlesFor(c.id);
    const palette = genPalette(c.id, c.tags ?? []);
    return {
      id: c.id,
      name: c.name,
      code,
      needles,
      palette,
      wires: [`${code}Q`, `${code}W`, `${code}E`, `${code}R`],
    };
  });

  champs.sort((a, b) => {
    const ka = a.code.charCodeAt(0) * 256 + a.code.charCodeAt(1);
    const kb = b.code.charCodeAt(0) * 256 + b.code.charCodeAt(1);
    return ka - kb || a.id.localeCompare(b.id);
  });

  console.log(`Generated ${champs.length} registry champions (${LEGACY_KEYS.size} legacy).`);

  const desktopLines = [
    "// AUTO-GENERATED by tools/gen_champion_registry.mjs — do not edit.",
    `// ${champs.length} champions (3-char wire: XXQ/XXW/XXE/XXR).`,
    "",
    "pub struct RegistryChampion {",
    "    pub needles: &'static [&'static str],",
    "    pub wires: [&'static str; 4],",
    "}",
    "",
    "pub const CHAMPION_REGISTRY: &[RegistryChampion] = &[",
  ];

  for (const c of champs) {
    const needleStr = c.needles.map((n) => `"${n}"`).join(", ");
    const wireStr = c.wires.map((w) => `"${w}"`).join(", ");
    desktopLines.push(`    RegistryChampion {`);
    desktopLines.push(`        needles: &[${needleStr}],`);
    desktopLines.push(`        wires: [${wireStr}],`);
    desktopLines.push(`    },`);
  }
  desktopLines.push("];");
  desktopLines.push("");
  desktopLines.push(`pub const REGISTRY_CHAMPION_COUNT: usize = ${champs.length};`);

  fs.writeFileSync(DESKTOP_OUT, desktopLines.join("\n") + "\n");

  const espLines = [
    "// AUTO-GENERATED by tools/gen_champion_registry.mjs — do not edit.",
    `// ${champs.length} themed palettes for 3-char wire codes.`,
    "",
    "use crate::primitives::ThemePalette;",
    "",
    "/// Sorted (code0, code1) → palette index.",
    "const REGISTRY_CODES: &[(u8, u8)] = &[",
  ];

  for (let i = 0; i < champs.length; i++) {
    const c = champs[i];
    espLines.push(`    (b'${c.code[0]}', b'${c.code[1]}'), // ${c.id}`);
  }

  espLines.push("];");
  espLines.push("");
  espLines.push("pub const REGISTRY_PALETTES: &[ThemePalette] = &[");

  for (const c of champs) {
    const p = c.palette;
    espLines.push(`    ThemePalette { // ${c.id}`);
    espLines.push(
      `        q_a: ${rgbTuple(p.q_a)}, q_b: ${rgbTuple(p.q_b)},`,
    );
    espLines.push(
      `        w_a: ${rgbTuple(p.w_a)}, w_b: ${rgbTuple(p.w_b)},`,
    );
    espLines.push(
      `        e_a: ${rgbTuple(p.e_a)}, e_b: ${rgbTuple(p.e_b)},`,
    );
    espLines.push(
      `        r_a: ${rgbTuple(p.r_a)}, r_b: ${rgbTuple(p.r_b)},`,
    );
    espLines.push(`    },`);
  }

  espLines.push("];");
  espLines.push("");
  espLines.push(
    "/// Lookup themed palette for 3-char wire prefix (bytes 0..2).",
  );
  espLines.push("#[must_use]");
  espLines.push("pub fn palette_for_wire_prefix(b0: u8, b1: u8) -> Option<ThemePalette> {");
  espLines.push("    let key = (b0, b1);");
  espLines.push("    REGISTRY_CODES");
  espLines.push("        .binary_search_by_key(&key, |&(a, b)| (a, b))");
  espLines.push("        .ok()");
  espLines.push("        .map(|i| REGISTRY_PALETTES[i])");
  espLines.push("}");

  fs.writeFileSync(ESP_OUT, espLines.join("\n") + "\n");
}

main();
