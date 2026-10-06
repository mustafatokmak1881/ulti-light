/** Ulti Light design tokens + idle themes (match desktop / ESP firmware). */

export const Colors = {
  bg: '#0a0f1a',
  card: '#121a2e',
  cardGradTop: '#18243d',
  text: '#e8eef8',
  muted: '#8fa3c4',
  accent: '#3d8bff',
  ok: '#3ecf8e',
  border: '#243556',
  warnText: '#ffd9a6',
  warnBg: 'rgba(255, 170, 70, 0.1)',
  warnBorder: 'rgba(255, 170, 70, 0.28)',
  infoText: '#a8d4ff',
  infoBg: 'rgba(61, 139, 255, 0.12)',
  infoBorder: 'rgba(61, 139, 255, 0.35)',
  connBg: 'rgba(12, 24, 44, 0.55)',
  connBorder: 'rgba(61, 139, 255, 0.22)',
  inputBg: 'rgba(36, 53, 86, 0.55)',
  testBorder: '#2a3f66',
  link: '#9ec0ff',
  stateIdle: '#9eb4d0',
  stateOk: '#3ecf8e',
  stateInfo: '#7eb8ff',
  stateWarn: '#ffb86a',
} as const;

export type IdleTheme = { id: number; name: string; previewHex: string };

export const IDLE_THEMES: IdleTheme[] = [
  { id: 0, name: 'Twilight', previewHex: '#3a7590' },
  { id: 1, name: 'Amber', previewHex: '#c46e1a' },
  { id: 2, name: 'Sunset', previewHex: '#c44a28' },
  { id: 3, name: 'Honey', previewHex: '#c9a030' },
  { id: 4, name: 'Moss', previewHex: '#3d8a45' },
  { id: 5, name: 'Orchid', previewHex: '#8a4a9a' },
  { id: 6, name: 'Rose', previewHex: '#b84a62' },
  { id: 7, name: 'Ice', previewHex: '#5a98b0' },
  { id: 8, name: 'Lavender', previewHex: '#7a68a8' },
  { id: 9, name: 'Coral', previewHex: '#c87050' },
  { id: 10, name: 'Colorful', previewHex: '#ff2a6a' },
  { id: 11, name: 'Neon Pulse', previewHex: '#ff00aa' },
  { id: 12, name: 'Ocean Drift', previewHex: '#1a6b8a' },
  { id: 13, name: 'Ember Storm', previewHex: '#c42818' },
  { id: 14, name: 'Aurora Soft', previewHex: '#4a9a7a' },
  { id: 15, name: 'Voltage', previewHex: '#00e5ff' },
];

export const BRIGHTNESS_DEFAULTS = { idle: 30, fx: 100, music: 17 } as const;

export const TEST_WIRES: { wire: string; label: string }[] = [
  { wire: 'R', label: 'LoL R' },
  { wire: 'Q', label: 'LoL Q' },
  { wire: 'W', label: 'LoL W' },
  { wire: 'E', label: 'LoL E' },
  { wire: 'A', label: 'LoL AA' },
  { wire: 'D', label: 'Death' },
  { wire: 'F', label: 'CS2 Fire' },
  { wire: 'CK', label: 'CS2 Kill' },
];

export const LED_MODES = [
  { value: 'auto', label: 'Auto' },
  { value: 'game', label: 'Game only' },
  { value: 'music', label: 'Music only' },
  { value: 'idle', label: 'Idle only' },
] as const;

/** Nordic UART Service (same as ESP firmware). */
export const NUS = {
  service: '6e400001-b5a3-f393-e0a9-e50e24dcca9e',
  rx: '6e400002-b5a3-f393-e0a9-e50e24dcca9e', // phone → device
  tx: '6e400003-b5a3-f393-e0a9-e50e24dcca9e', // device → phone
  deviceName: 'ULTI-LIGHT',
} as const;
