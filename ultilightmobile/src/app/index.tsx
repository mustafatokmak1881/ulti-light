import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  View,
  Text,
  TextInput,
  Pressable,
  ScrollView,
  StyleSheet,
  Platform,
  Linking,
  AppState,
} from 'react-native';
import { SafeAreaView } from 'react-native-safe-area-context';
import Slider from '@react-native-community/slider';
import { Audio } from 'expo-av';

import { BRIGHTNESS_DEFAULTS, Colors, IDLE_THEMES, type IdleTheme } from '@/constants/ulti';
import {
  connectBluetooth,
  getBlePhase,
  isBleConnected,
  onBlePhase,
  sendLine as bleSendLine,
  sendLines as bleSendLines,
  type BlePhase,
} from '@/services/bleNus';
import { brightnessLine, themeLine, wifiProvisionLines } from '@/services/wire';
import {
  getWifiDevices,
  onWifiDevices,
  sendLine as udpSendLine,
  startUdpDiscovery,
  refreshUdpDiscovery,
  type WifiDevice,
} from '@/services/udpLink';
import {
  isPhoneMusicRunning,
  pushMusicLevel,
  startPhoneMusicUdp,
  stopPhoneMusicUdp,
} from '@/services/phoneMusic';

type Tone = 'idle' | 'ok' | 'info' | 'warn';

const BLE_LABEL: Record<BlePhase, { text: string; tone: Tone }> = {
  idle: { text: 'Idle — press Scan', tone: 'idle' },
  scanning: { text: 'Scanning Bluetooth…', tone: 'info' },
  connecting: { text: 'Linking Bluetooth…', tone: 'info' },
  connected: { text: 'Connected (setup)', tone: 'ok' },
  failed: { text: 'Failed — press Scan', tone: 'warn' },
  unavailable: { text: 'Dev build + BLE required', tone: 'warn' },
};

function stateColor(tone: Tone) {
  if (tone === 'ok') return Colors.stateOk;
  if (tone === 'info') return Colors.stateInfo;
  if (tone === 'warn') return Colors.stateWarn;
  return Colors.stateIdle;
}

/** Prefer BLE when linked; also mirror text commands over WiFi UDP. */
async function sendToDevices(line: string) {
  let ok = false;
  if (isBleConnected()) {
    await bleSendLine(line);
    ok = true;
  }
  if (udpSendLine(line)) ok = true;
  if (!ok) throw new Error('No device linked (Bluetooth Scan or same WiFi as ESP).');
}

export default function HomeScreen() {
  const [subtitle, setSubtitle] = useState('Starting…');
  const [blePhase, setBlePhase] = useState<BlePhase>(getBlePhase());
  const [wifiDevices, setWifiDevices] = useState<WifiDevice[]>(getWifiDevices());
  const [banner, setBanner] = useState<{ text: string; tone: 'info' | 'warn' | 'ok' } | null>({
    text: 'Plug is desktop-only. Use Bluetooth to push WiFi, then Idle / Music over WiFi UDP.',
    tone: 'info',
  });
  const [error, setError] = useState<string | null>(null);

  const [themeId, setThemeId] = useState(10);
  const [idleBri, setIdleBri] = useState(BRIGHTNESS_DEFAULTS.idle);
  const [musicBri, setMusicBri] = useState(BRIGHTNESS_DEFAULTS.music);
  const [ledMode, setLedMode] = useState<'auto' | 'music' | 'idle'>('auto');

  const [ssid, setSsid] = useState('SUPERONLINE_WiFi_5G_1597');
  const [pass, setPass] = useState('');
  const [provisionMsg, setProvisionMsg] = useState('');
  const [busy, setBusy] = useState(false);
  const [musicOn, setMusicOn] = useState(false);

  const recordingRef = useRef<Audio.Recording | null>(null);
  const themeMeta = useMemo(
    () => IDLE_THEMES.find((t) => t.id === themeId) ?? IDLE_THEMES[10],
    [themeId]
  );

  useEffect(() => {
    startUdpDiscovery().catch(() => {});
    const sub = AppState.addEventListener('change', (state) => {
      if (state === 'active') {
        refreshUdpDiscovery().catch(() => {});
      }
    });
    return () => {
      try {
        sub.remove();
      } catch {}
    };
    const offBle = onBlePhase((p) => {
      setBlePhase(p);
      if (p === 'connected') {
        setSubtitle('Bluetooth linked');
        setBanner({ text: 'Device linked — push WiFi or control Idle / Music.', tone: 'ok' });
      } else if (p === 'scanning') {
        setSubtitle('Scanning Bluetooth…');
        setBanner({ text: 'Looking for ULTI-LIGHT…', tone: 'info' });
      }
    });
    const offWifi = onWifiDevices(setWifiDevices);
    return () => {
      offBle();
      offWifi();
      stopPhoneMusicUdp();
      stopMetering();
    };
  }, []);

  useEffect(() => {
    const wifiN = wifiDevices.length;
    if (blePhase === 'connected' && wifiN > 0) {
      setSubtitle(`BT + ${wifiN} WiFi device${wifiN > 1 ? 's' : ''}`);
    } else if (blePhase === 'connected') {
      setSubtitle('Bluetooth linked');
    } else if (wifiN > 0) {
      setSubtitle(`${wifiN} WiFi Ulti Light`);
    } else if (blePhase !== 'scanning') {
      setSubtitle('Waiting for USB or WiFi');
    }
  }, [blePhase, wifiDevices]);

  const stopMetering = async () => {
    try {
      const rec = recordingRef.current;
      recordingRef.current = null;
      if (rec) {
        await rec.stopAndUnloadAsync();
      }
    } catch {}
  };

  const startMetering = async () => {
    await Audio.requestPermissionsAsync();
    await Audio.setAudioModeAsync({
      allowsRecordingIOS: true,
      playsInSilentModeIOS: true,
    });
    const rec = new Audio.Recording();
    await rec.prepareToRecordAsync({
      ...Audio.RecordingOptionsPresets.LOW_QUALITY,
      isMeteringEnabled: true,
    });
    rec.setOnRecordingStatusUpdate((st) => {
      if (!st.isRecording || st.metering == null) return;
      // metering ~ -160..0 dB → 0..1
      const db = st.metering;
      const level = Math.max(0, Math.min(1, (db + 50) / 50));
      pushMusicLevel(level);
    });
    await rec.startAsync();
    recordingRef.current = rec;
  };

  const onTogglePhoneMusic = async () => {
    setError(null);
    if (musicOn || isPhoneMusicRunning()) {
      stopPhoneMusicUdp();
      await stopMetering();
      setMusicOn(false);
      setBanner({ text: 'Phone music → WiFi stopped.', tone: 'info' });
      return;
    }
    try {
      await startPhoneMusicUdp();
      await startMetering();
      setMusicOn(true);
      setBanner({
        text: 'Phone music → WiFi UDP active. Play audio on the phone (same network as ESP).',
        tone: 'ok',
      });
    } catch (e: any) {
      setError(String(e?.message || e));
      stopPhoneMusicUdp();
      await stopMetering();
      setMusicOn(false);
    }
  };

  const onScan = async () => {
    setError(null);
    setBusy(true);
    try {
      await connectBluetooth();
      await bleSendLines([
        themeLine(themeId),
        brightnessLine('idle', idleBri),
        brightnessLine('music', musicBri),
      ]);
    } catch (e: any) {
      setError(String(e?.message || e));
    } finally {
      setBusy(false);
    }
  };

  const onProvision = async () => {
    const s = ssid.trim();
    if (!s) {
      setProvisionMsg('Enter WiFi SSID.');
      return;
    }
    if (!isBleConnected()) {
      setProvisionMsg('Connect Bluetooth first (Scan).');
      return;
    }
    setBusy(true);
    setProvisionMsg('Sending over Bluetooth…');
    try {
      await bleSendLines(wifiProvisionLines(s, pass));
      setProvisionMsg('Sent WSSID / WPASS / WAPPLY — device joins AP.');
      setBanner({ text: 'WiFi credentials pushed. Wait for device on WiFi list.', tone: 'ok' });
    } catch (e: any) {
      setProvisionMsg(String(e?.message || e));
      setError(String(e?.message || e));
    } finally {
      setBusy(false);
    }
  };

  const onTheme = async (t: IdleTheme) => {
    setThemeId(t.id);
    try {
      await sendToDevices(themeLine(t.id));
    } catch (e: any) {
      setError(String(e?.message || e));
    }
  };

  const commitBri = async (kind: 'idle' | 'music', value: number) => {
    if (kind === 'idle') setIdleBri(value);
    else setMusicBri(value);
    try {
      await sendToDevices(brightnessLine(kind, value));
    } catch (e: any) {
      setError(String(e?.message || e));
    }
  };

  const resetBrightness = async () => {
    setIdleBri(BRIGHTNESS_DEFAULTS.idle);
    setMusicBri(BRIGHTNESS_DEFAULTS.music);
    try {
      await sendToDevices(brightnessLine('idle', BRIGHTNESS_DEFAULTS.idle));
      await sendToDevices(brightnessLine('music', BRIGHTNESS_DEFAULTS.music));
    } catch (e: any) {
      setError(String(e?.message || e));
    }
  };

  const bleUi = BLE_LABEL[blePhase];
  const wifiConnected = wifiDevices.length > 0;
  const dotColor =
    blePhase === 'connected' || wifiConnected
      ? Colors.ok
      : blePhase === 'scanning'
        ? Colors.accent
        : Colors.muted;

  return (
    <View style={styles.root}>
      <SafeAreaView style={styles.safe} edges={['top', 'bottom']}>
        <ScrollView
          contentContainerStyle={styles.scroll}
          keyboardShouldPersistTaps="handled"
          showsVerticalScrollIndicator={false}
        >
          <View style={styles.card}>
            <View style={styles.glow} pointerEvents="none" />

            <View style={styles.header}>
              <Text style={styles.title}>Ulti Light</Text>
              <Text style={styles.subtitle}>{subtitle}</Text>
              <Text style={[styles.statusDot, { color: dotColor }]}>●</Text>
            </View>

            {banner && (
              <View
                style={[
                  styles.banner,
                  banner.tone === 'ok' && styles.bannerOk,
                  banner.tone === 'info' && styles.bannerInfo,
                  banner.tone === 'warn' && styles.bannerWarn,
                ]}
              >
                <Text
                  style={[
                    styles.bannerText,
                    banner.tone === 'ok' && { color: Colors.ok },
                    banner.tone === 'info' && { color: Colors.infoText },
                    banner.tone === 'warn' && { color: Colors.warnText },
                  ]}
                >
                  {banner.text}
                </Text>
              </View>
            )}

            {/* Connection — same rows as Tauri */}
            <View style={styles.connPanel}>
              <View style={styles.connRow}>
                <Text style={styles.connLabel}>USB</Text>
                <Text style={[styles.connState, { color: Colors.stateIdle }]}>Desktop only</Text>
              </View>
              <View style={[styles.connRow, styles.connRowBorder]}>
                <Text style={styles.connLabel}>WiFi</Text>
                <Text
                  style={[
                    styles.connState,
                    { color: wifiConnected ? Colors.stateOk : Colors.stateIdle },
                  ]}
                >
                  {wifiConnected
                    ? `Connected (${wifiDevices.length})`
                    : 'Waiting for device'}
                </Text>
              </View>
              <View style={[styles.connRow, styles.connRowBorder]}>
                <Text style={styles.connLabel}>BT</Text>
                <Text style={[styles.connState, { color: stateColor(bleUi.tone), flex: 1 }]}>
                  {bleUi.text}
                </Text>
                <Pressable onPress={onScan} disabled={busy} hitSlop={8}>
                  <Text style={styles.linkBtn}>Scan</Text>
                </Pressable>
              </View>

              {wifiDevices.length > 0 && (
                <View style={styles.wifiList}>
                  <Text style={styles.sectionLabel}>Discovered devices</Text>
                  <Text style={styles.wifiCount}>
                    {wifiDevices.length === 1
                      ? '1 UltiLight connected'
                      : `${wifiDevices.length} UltiLight connected`}
                  </Text>
                  {wifiDevices.map((d) => (
                    <Pressable
                      key={d.ip}
                      onPress={() => Linking.openURL(`http://${d.ip}/`)}
                      style={styles.wifiRow}
                    >
                      <Text style={styles.wifiIp}>{d.ip}</Text>
                      <View
                        style={[
                          styles.actBadge,
                          d.activity === 'music' && styles.actMusic,
                          d.activity === 'game' && styles.actGame,
                        ]}
                      >
                        <Text style={styles.actBadgeText}>{d.activity}</Text>
                      </View>
                      <Text style={styles.portTag}>UDP :42424 · HTTP :80</Text>
                    </Pressable>
                  ))}
                  <Text style={styles.hint}>
                    Tap IP → status page. Phone music uses UDP :42424
                  </Text>
                </View>
              )}

              {/* WiFi provision — same as Tauri */}
              <View style={styles.wifiBox}>
                <Text style={styles.sectionLabel}>WiFi SSID</Text>
                <TextInput
                  style={styles.input}
                  value={ssid}
                  onChangeText={setSsid}
                  placeholder="SUPERONLINE_WiFi_5G_1597"
                  placeholderTextColor={Colors.muted}
                  maxLength={32}
                  autoCapitalize="none"
                  autoCorrect={false}
                />
                <Text style={[styles.sectionLabel, { marginTop: 10 }]}>Password</Text>
                <TextInput
                  style={styles.input}
                  value={pass}
                  onChangeText={setPass}
                  placeholder="••••••••"
                  placeholderTextColor={Colors.muted}
                  maxLength={63}
                  secureTextEntry
                  autoCapitalize="none"
                />
                <Pressable onPress={onProvision} disabled={busy} style={{ marginTop: 10 }}>
                  <Text style={styles.linkBtn}>Push WiFi to devices (BT)</Text>
                </Pressable>
                {!!provisionMsg && <Text style={styles.hint}>{provisionMsg}</Text>}
              </View>
            </View>

            {/* Theme */}
            <View style={styles.panel}>
              <Text style={styles.sectionLabel}>Theme</Text>
              <View style={styles.themePicker}>
                <View style={[styles.swatch, { backgroundColor: themeMeta.previewHex }]} />
                <ScrollView horizontal showsHorizontalScrollIndicator={false}>
                  {IDLE_THEMES.map((t) => {
                    const on = t.id === themeId;
                    return (
                      <Pressable
                        key={t.id}
                        onPress={() => onTheme(t)}
                        style={[styles.themeChip, on && styles.themeChipOn]}
                      >
                        <View style={[styles.themeDot, { backgroundColor: t.previewHex }]} />
                        <Text style={[styles.themeChipText, on && styles.themeChipTextOn]}>
                          {t.name}
                        </Text>
                      </Pressable>
                    );
                  })}
                </ScrollView>
              </View>
            </View>

            {/* Brightness Idle + Music only */}
            <View style={styles.panel}>
              <View style={styles.rowHead}>
                <Text style={styles.sectionLabel}>Brightness</Text>
                <Pressable onPress={resetBrightness} hitSlop={8}>
                  <Text style={styles.linkBtn}>Default</Text>
                </Pressable>
              </View>
              <SliderRow
                label="Idle"
                value={idleBri}
                onChange={setIdleBri}
                onComplete={(v) => commitBri('idle', v)}
              />
              <SliderRow
                label="Music"
                value={musicBri}
                onChange={setMusicBri}
                onComplete={(v) => commitBri('music', v)}
              />
            </View>

            {/* LED mode — no Game */}
            <View style={styles.panel}>
              <Text style={styles.sectionLabel}>LED mode</Text>
              <View style={styles.modeRow}>
                {(
                  [
                    { value: 'auto', label: 'Auto' },
                    { value: 'music', label: 'Music only' },
                    { value: 'idle', label: 'Idle only' },
                  ] as const
                ).map((m) => {
                  const on = ledMode === m.value;
                  return (
                    <Pressable
                      key={m.value}
                      onPress={() => setLedMode(m.value)}
                      style={[styles.modeChip, on && styles.modeChipOn]}
                    >
                      <Text style={[styles.modeChipText, on && styles.modeChipTextOn]}>
                        {m.label}
                      </Text>
                    </Pressable>
                  );
                })}
              </View>
            </View>

            {/* Phone music → WiFi */}
            <View style={styles.panel}>
              <Text style={styles.sectionLabel}>Music (phone → WiFi)</Text>
              <Text style={styles.testHint}>
                Same UDP binary frames as desktop. ESP must be on this WiFi (after BT provision).
              </Text>
              <Pressable
                onPress={onTogglePhoneMusic}
                style={[styles.musicBtn, musicOn && styles.musicBtnOn]}
              >
                <Text style={[styles.musicBtnText, musicOn && styles.musicBtnTextOn]}>
                  {musicOn ? 'Stop phone music stream' : 'Start phone music → UDP'}
                </Text>
              </Pressable>
            </View>

            {error && (
              <View style={styles.errorBox}>
                <Text style={styles.errorText}>{error}</Text>
              </View>
            )}
          </View>
        </ScrollView>
      </SafeAreaView>
    </View>
  );
}

function SliderRow({
  label,
  value,
  onChange,
  onComplete,
}: {
  label: string;
  value: number;
  onChange: (n: number) => void;
  onComplete: (n: number) => void;
}) {
  return (
    <View style={styles.sliderBlock}>
      <View style={styles.sliderTop}>
        <Text style={styles.sliderLabel}>{label}</Text>
        <Text style={styles.sliderValue}>%{value}</Text>
      </View>
      <Slider
        style={styles.slider}
        minimumValue={0}
        maximumValue={100}
        step={1}
        value={value}
        onValueChange={(v) => onChange(Math.round(v))}
        onSlidingComplete={(v) => onComplete(Math.round(v))}
        minimumTrackTintColor={Colors.accent}
        maximumTrackTintColor="#2a3f66"
        thumbTintColor={Colors.accent}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  root: { flex: 1, backgroundColor: Colors.bg },
  safe: { flex: 1 },
  scroll: { paddingVertical: 16, paddingHorizontal: 16, alignItems: 'center' },
  card: {
    width: '100%',
    maxWidth: 360,
    borderRadius: 16,
    padding: 18,
    backgroundColor: Colors.card,
    borderWidth: 1,
    borderColor: Colors.border,
    overflow: 'hidden',
    ...Platform.select({
      ios: {
        shadowColor: '#000',
        shadowOpacity: 0.45,
        shadowRadius: 24,
        shadowOffset: { width: 0, height: 12 },
      },
      android: { elevation: 8 },
    }),
  },
  glow: {
    position: 'absolute',
    top: -80,
    alignSelf: 'center',
    width: 220,
    height: 220,
    borderRadius: 110,
    backgroundColor: 'rgba(61, 139, 255, 0.18)',
  },
  header: { alignItems: 'center', marginBottom: 10 },
  title: { color: Colors.text, fontSize: 22, fontWeight: '650', marginBottom: 4 },
  subtitle: { color: Colors.muted, fontSize: 14 },
  statusDot: { marginTop: 6, fontSize: 12 },
  banner: {
    marginBottom: 12,
    paddingVertical: 8,
    paddingHorizontal: 12,
    borderRadius: 10,
    borderWidth: 1,
  },
  bannerInfo: { backgroundColor: Colors.infoBg, borderColor: Colors.infoBorder },
  bannerWarn: { backgroundColor: Colors.warnBg, borderColor: Colors.warnBorder },
  bannerOk: {
    backgroundColor: 'rgba(62, 207, 142, 0.1)',
    borderColor: 'rgba(62, 207, 142, 0.35)',
  },
  bannerText: { fontSize: 12, lineHeight: 17, textAlign: 'center' },
  connPanel: {
    marginBottom: 4,
    padding: 10,
    borderRadius: 10,
    borderWidth: 1,
    borderColor: Colors.connBorder,
    backgroundColor: Colors.connBg,
  },
  connRow: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: 8,
    paddingVertical: 4,
  },
  connRowBorder: {
    marginTop: 6,
    paddingTop: 8,
    borderTopWidth: 1,
    borderTopColor: 'rgba(61, 139, 255, 0.12)',
  },
  connLabel: {
    color: Colors.muted,
    fontWeight: '600',
    fontSize: 12,
    letterSpacing: 0.4,
    width: 36,
  },
  connState: { textAlign: 'right', fontSize: 12 },
  linkBtn: {
    color: Colors.link,
    fontSize: 12,
    fontWeight: '600',
    textDecorationLine: 'underline',
  },
  wifiList: {
    marginTop: 10,
    padding: 8,
    borderRadius: 8,
    backgroundColor: 'rgba(125, 211, 252, 0.06)',
    borderWidth: 1,
    borderColor: 'rgba(125, 211, 252, 0.15)',
  },
  wifiCount: { color: Colors.text, fontSize: 13, fontWeight: '600', marginBottom: 6 },
  wifiRow: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', marginBottom: 4, gap: 6 },
  wifiIp: { color: '#7dd3fc', fontFamily: Platform.OS === 'ios' ? 'Menlo' : 'monospace', fontSize: 13 },
  actBadge: {
    paddingHorizontal: 6,
    paddingVertical: 2,
    borderRadius: 999,
    backgroundColor: 'rgba(156, 163, 175, 0.2)',
  },
  actMusic: { backgroundColor: 'rgba(167, 139, 250, 0.25)' },
  actGame: { backgroundColor: 'rgba(52, 211, 153, 0.2)' },
  actBadgeText: {
    color: '#d1d5db',
    fontSize: 10,
    fontWeight: '600',
    textTransform: 'uppercase',
  },
  portTag: { color: '#9ca3af', fontSize: 11 },
  wifiBox: { marginTop: 12 },
  sectionLabel: {
    fontSize: 11,
    letterSpacing: 0.8,
    textTransform: 'uppercase',
    color: Colors.muted,
    marginBottom: 6,
  },
  input: {
    borderWidth: 1,
    borderColor: Colors.border,
    backgroundColor: Colors.inputBg,
    borderRadius: 8,
    paddingHorizontal: 12,
    paddingVertical: 10,
    color: Colors.text,
    fontSize: 14,
  },
  hint: { marginTop: 6, fontSize: 12, color: Colors.muted, lineHeight: 16 },
  panel: {
    marginTop: 12,
    paddingTop: 12,
    borderTopWidth: 1,
    borderTopColor: 'rgba(61, 139, 255, 0.12)',
  },
  rowHead: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    marginBottom: 6,
  },
  themePicker: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  swatch: {
    width: 18,
    height: 18,
    borderRadius: 9,
    borderWidth: 1,
    borderColor: 'rgba(255,255,255,0.15)',
  },
  themeChip: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: 6,
    paddingHorizontal: 10,
    paddingVertical: 7,
    borderRadius: 999,
    borderWidth: 1,
    borderColor: Colors.testBorder,
    backgroundColor: Colors.inputBg,
    marginRight: 6,
  },
  themeChipOn: {
    borderColor: Colors.accent,
    backgroundColor: 'rgba(61, 139, 255, 0.15)',
  },
  themeDot: { width: 8, height: 8, borderRadius: 4 },
  themeChipText: { color: Colors.stateIdle, fontSize: 12 },
  themeChipTextOn: { color: Colors.text, fontWeight: '600' },
  sliderBlock: { marginBottom: 8 },
  sliderTop: { flexDirection: 'row', justifyContent: 'space-between', marginBottom: 2 },
  sliderLabel: { color: '#c5d4ec', fontSize: 13 },
  sliderValue: { color: Colors.muted, fontSize: 12 },
  slider: { width: '100%', height: 36 },
  modeRow: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  modeChip: {
    paddingHorizontal: 12,
    paddingVertical: 8,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: Colors.testBorder,
    backgroundColor: Colors.inputBg,
  },
  modeChipOn: {
    borderColor: Colors.accent,
    backgroundColor: 'rgba(61, 139, 255, 0.15)',
  },
  modeChipText: { color: Colors.stateIdle, fontSize: 12 },
  modeChipTextOn: { color: Colors.text, fontWeight: '600' },
  testHint: { marginBottom: 8, fontSize: 12, color: Colors.muted, lineHeight: 16, opacity: 0.85 },
  musicBtn: {
    paddingVertical: 12,
    borderRadius: 10,
    borderWidth: 1,
    borderColor: Colors.testBorder,
    backgroundColor: Colors.inputBg,
    alignItems: 'center',
  },
  musicBtnOn: {
    borderColor: Colors.ok,
    backgroundColor: 'rgba(62, 207, 142, 0.12)',
  },
  musicBtnText: { color: Colors.text, fontWeight: '600', fontSize: 13 },
  musicBtnTextOn: { color: Colors.ok },
  errorBox: {
    marginTop: 12,
    padding: 10,
    borderRadius: 8,
    backgroundColor: 'rgba(255,100,100,0.1)',
    borderWidth: 1,
    borderColor: 'rgba(255,100,100,0.35)',
  },
  errorText: { color: '#ff9a9a', fontSize: 12, lineHeight: 16 },
});
