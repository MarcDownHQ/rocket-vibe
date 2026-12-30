import { useFocusEffect, useRouter } from 'expo-router';
import Drawer, {
  DrawerKeyboardDismissMode,
  type DrawerLayoutMethods,
} from 'react-native-gesture-handler/ReanimatedDrawerLayout';
import { useHardwareBack } from './hardwareBack.ts';
import { Icon } from './icon.tsx';
import { type ReactNode, useCallback, useRef, useState } from 'react';
import {
  Alert,
  AppState,
  Image,
  Keyboard,
  useWindowDimensions,
  type ImageSourcePropType,
  ScrollView,
  StyleSheet,
  Text,
  View,
} from 'react-native';
import { dismissible } from './alerts.ts';
import { disabledServers, setServerDisabled } from './disabledServerStore.ts';

import type { AccountUnread } from '@rocket-vibe/provider-api/session';
import type { Session } from '../lib/auth.ts';
import { providerMark, type ProviderMark } from '../lib/providerMark.ts';
import { serverIconUri } from '../lib/serverIcon.ts';
import { nativeRoomsUnread, serverHost, subscriptionsUnread } from '../lib/accountUnread.ts';
import { disabledLast } from '../lib/disabledServers.ts';
import { listKnownServers, prepareNativeSession, readSession } from '../lib/sessionStore.ts';
import { clientForSession } from '../lib/sessionTransport.ts';
import { transportFor } from '../providers/vibez/auth.ts';
import { useServerAdmin } from './adminAccess.ts';
import { useT } from './i18n.ts';
import { AvatarTile } from './kit.tsx';
import { onServerUnread } from './serverDots.ts';
import { useSession } from './session.tsx';
import { Tappable } from './tappable.tsx';
import { type Colors, FONTS } from './theme.ts';
import { mattermostUnread } from '../providers/mattermost/auth.ts';
import { slackUnread } from '@rocket-vibe/provider-slack/auth';

/** A tile whose server icon is unknown, absent or unreadable shows its
 *  provider's mark (`lib/providerMark.ts`), a Vibez server the app's icon. */
const APP_ICON: ImageSourcePropType = require('../assets/icon.png');
const MARKS: Record<ProviderMark, ImageSourcePropType> = {
  rocketchat: require('../assets/brands/rocketchat.png'),
  mattermost: require('../assets/brands/mattermost.png'),
  kchat: require('../assets/brands/kchat.png'),
  slack: require('../assets/brands/slack.png'),
  teams: require('../assets/brands/teams.png'),
  whatsapp: require('../assets/brands/whatsapp.png'),
};

function fallbackIcon(kind: Session['kind']): ImageSourcePropType {
  const mark = providerMark(kind);
  return mark === null ? APP_ICON : MARKS[mark];
}

const POLL_MS = 60_000;
const TILE = 44;

function unreadWithout(old: ReadonlyMap<string, AccountUnread>, host: string): ReadonlyMap<string, AccountUnread> {
  if (!old.has(host)) return old;
  const next = new Map(old);
  next.delete(host);
  return next;
}

/** One read of an account that is not open. Its token is never revoked from here. */
async function accountUnread(session: Session): Promise<AccountUnread> {
  if (session.kind === 'vibez') {
    const fresh = await prepareNativeSession(session);
    return nativeRoomsUnread(await transportFor(fresh).rooms());
  }
  if (session.kind === 'mattermost' || session.kind === 'kchat') return mattermostUnread(session);
  if (session.kind === 'slack') return slackUnread(session);
  // No server to ask: its engine counts in the app itself, shown once open.
  if (session.kind === 'whatsapp') return 'none';
  return subscriptionsUnread(await clientForSession(session, () => {}).get('subscriptions.get'));
}

export function ServerRail({ c, actions, children }: { c: Colors; actions: ReactNode; children: ReactNode }) {
  const drawer = useRef<DrawerLayoutMethods>(null);
  const { width } = useWindowDimensions();
  const [shown, setShown] = useState(false);
  const close = useCallback(() => drawer.current?.closeDrawer(), []);
  useHardwareBack(shown, close);
  useFocusEffect(useCallback(() => close, [close]));
  const t = useT();
  const router = useRouter();
  const { state, switchServer } = useSession();
  const active = state.phase === 'connected' ? serverHost(state.session.baseUrl) : null;
  const [accounts, setAccounts] = useState<Session[]>([]);
  const [unread, setUnread] = useState<ReadonlyMap<string, AccountUnread>>(new Map());
  const [switching, setSwitching] = useState<string | null>(null);
  const [disabled, setDisabled] = useState<ReadonlySet<string>>(disabledServers());
  /** Each server's own icon (`lib/serverIcon.ts`), by host; absent keeps the provider's mark. */
  const [icons, setIcons] = useState<ReadonlyMap<string, string>>(new Map());
  const visits = useRef(0);
  // The poll reads these without being rebuilt at every change.
  const accountsRef = useRef<Session[]>([]);
  const activeRef = useRef(active);
  const admin = useServerAdmin();

  const mark = useCallback((host: string, state: AccountUnread) => {
    if (host === activeRef.current) return;
    setUnread((old) => {
      if (state === 'none') return unreadWithout(old, host);
      return old.get(host) === state ? old : new Map(old).set(host, state);
    });
  }, []);

  const poll = useCallback(() => {
    for (const session of accountsRef.current) {
      const host = serverHost(session.baseUrl);
      if (host === activeRef.current || disabledServers().has(host)) continue;
      // A failure (offline, a server refusing for a moment) leaves the dot as it was.
      accountUnread(session).then(
        (state) => mark(host, state),
        () => {},
      );
    }
  }, [mark]);

  const load = useCallback(async () => {
    const sessions = await Promise.all(
      (await listKnownServers()).map((url) => readSession(url).catch(() => null)),
    );
    const found = disabledLast(
      sessions.filter((s): s is Session => s !== null),
      (s) => serverHost(s.baseUrl),
      disabledServers(),
    );
    accountsRef.current = found;
    setAccounts(found);
    setDisabled(disabledServers());
    poll();
    // Each icon as soon as it is known (`lib/serverIcon.ts` reads a server
    // once per session); a read that concludes nothing keeps what is shown,
    // and a later visit's answers win over this one's.
    const visit = ++visits.current;
    for (const s of found) {
      const host = serverHost(s.baseUrl);
      void serverIconUri(s.baseUrl, s.kind).then((uri) => {
        if (uri === undefined || visit !== visits.current) return;
        setIcons((old) => {
          if ((old.get(host) ?? null) === uri) return old;
          const next = new Map(old);
          if (uri === null) next.delete(host);
          else next.set(host, uri);
          return next;
        });
      });
    }
  }, [poll]);

  // Read again on each visit and each switch (an account added or signed out
  // meanwhile), and polled only while the home screen is shown and the app in
  // the foreground.
  useFocusEffect(
    useCallback(() => {
      activeRef.current = active;
      void load().catch(() => {});
      const timer = setInterval(() => {
        if (AppState.currentState === 'active') poll();
      }, POLL_MS);
      const back = AppState.addEventListener('change', (next) => {
        if (next === 'active') poll();
      });
      const pushed = onServerUnread((host) =>
        setUnread((old) => (old.has(host) || host === activeRef.current ? old : new Map(old).set(host, 'unread'))),
      );
      return () => {
        clearInterval(timer);
        back.remove();
        pushed();
      };
    }, [load, poll, mark, active]),
  );

  const toggleDisabled = useCallback(
    (session: Session, disable: boolean) => {
      const host = serverHost(session.baseUrl);
      if (disable && host === activeRef.current) {
        const next = accountsRef.current.find((s) => {
          const other = serverHost(s.baseUrl);
          return other !== host && !disabledServers().has(other);
        });
        if (next === undefined) {
          Alert.alert(
            t('rail.disable'),
            t('rail.disableLast'),
            [{ text: t('common.cancel'), style: 'cancel' }],
            dismissible(),
          );
          return;
        }
        setServerDisabled(host, true);
        setUnread((old) => unreadWithout(old, host));
        void load().catch(() => {});
        switchServer(next.baseUrl).catch(() => {});
        return;
      }
      setServerDisabled(host, disable);
      if (disable) setUnread((old) => unreadWithout(old, host));
      void load().catch(() => {});
      if (!disable) switchServer(session.baseUrl).catch(() => {});
    },
    [load, switchServer, t],
  );

  const open = useCallback(
    (session: Session) => {
      const host = serverHost(session.baseUrl);
      if (disabledServers().has(host)) {
        const name = session.kind === 'whatsapp' ? 'WhatsApp' : host.replace(/^www\./, '');
        Alert.alert(
          t('rail.enableTitle', { server: name }),
          t('rail.enableBody'),
          [
            { text: t('common.cancel'), style: 'cancel' },
            { text: t('rail.enable'), onPress: () => toggleDisabled(session, false) },
          ],
          dismissible(),
        );
        return;
      }
      if (host === activeRef.current || switching !== null) return;
      setSwitching(host);
      // Its unread now shows in its own room list.
      setUnread((old) => unreadWithout(old, host));
      switchServer(session.baseUrl).finally(() => setSwitching(null));
    },
    [switchServer, switching, t, toggleDisabled],
  );

  if (state.phase !== 'connected' || !active) return null;
  const current = state.session;
  const title = current.kind === 'whatsapp' ? 'WhatsApp' : active.replace(/^www\./, '');
  const dots = accounts
    .map((s) => serverHost(s.baseUrl))
    .filter((h) => h !== active && !disabled.has(h))
    .map((h) => unread.get(h));
  const alert = dots.includes('attention') ? c.alert : dots.includes('unread') ? c.yellow : null;
  const panel = (
    <View style={{ flex: 1, padding: 12 }}>
      <View style={styles.row}>
        <Text style={{ flex: 1, fontFamily: FONTS.titleStrong, fontSize: 22, color: c.text }}>
          {t('rail.servers')}
        </Text>
        <Tappable
          onPress={close}
          accessibilityRole="button"
          accessibilityLabel={t('common.close')}
          style={styles.add}
        >
          <Icon name="window-close" color={c.secondaryText} />
        </Tappable>
      </View>
      <ScrollView contentContainerStyle={styles.list} showsVerticalScrollIndicator={false}>
        {accounts.map((session) => {
          const host = serverHost(session.baseUrl);
          const isOpen = host === active;
          const off = disabled.has(host);
          const name = session.kind === 'whatsapp' ? 'WhatsApp' : host.replace(/^www\./, '');
          return (
            <Tappable
              key={host}
              onPress={() => {
                close();
                open(session);
              }}
              onLongPress={() =>
                Alert.alert(
                  name,
                  `@${session.username}`,
                  [
                    { text: t('common.cancel'), style: 'cancel' },
                    ...(isOpen && admin !== null
                      ? [
                          {
                            text: t('settings.admin'),
                            onPress: () => {
                              close();
                              router.push('/admin');
                            },
                          },
                        ]
                      : []),
                    {
                      text: t(off ? 'rail.enable' : 'rail.disable'),
                      onPress: () => toggleDisabled(session, !off),
                    },
                  ],
                  dismissible(),
                )
              }
              accessibilityRole="button"
              accessibilityState={{ selected: isOpen, busy: switching === host, disabled: off }}
              accessibilityLabel={
                off
                  ? t('rail.disabled', { server: `${name} · @${session.username}` })
                  : `${name} · @${session.username}`
              }
              style={({ pressed }) => [
                styles.slot,
                {
                  backgroundColor: isOpen ? `${c.accent}18` : 'transparent',
                  opacity: off ? 0.35 : pressed || switching === host ? 0.6 : 1,
                },
              ]}
            >
              {isOpen && <View style={[styles.activeMark, { backgroundColor: c.accent }]} />}
              <AvatarTile
                c={c}
                hueKey={host}
                uri={icons.get(host)}
                size={TILE}
                radius={15}
                child={<Image source={fallbackIcon(session.kind)} resizeMode="contain" style={styles.appIcon} />}
              />
              <View style={{ flex: 1 }}>
                <Text numberOfLines={1} style={{ color: c.text, fontSize: 16, fontFamily: FONTS.bodyStrong }}>
                  {name}
                </Text>
                <Text numberOfLines={1} style={{ color: c.secondaryText }}>
                  @{session.username}
                </Text>
              </View>
              {!isOpen && !off && unread.has(host) && (
                <View
                  style={[
                    styles.dot,
                    {
                      backgroundColor: unread.get(host) === 'attention' ? c.alert : c.yellow,
                      borderColor: c.deepCard,
                    },
                  ]}
                />
              )}
            </Tappable>
          );
        })}
        <Tappable
          onPress={() => {
            close();
            router.push('/login?change=1');
          }}
          accessibilityRole="button"
          accessibilityLabel={t('rail.add')}
          style={({ pressed }) => [styles.slot, { opacity: pressed ? 0.6 : 1 }]}
        >
          <View style={[styles.add, { backgroundColor: c.card }]}>
            <Text style={[styles.plus, { color: c.cyan }]}>+</Text>
          </View>
          <Text style={{ flex: 1, fontFamily: FONTS.bodyStrong, color: c.cyan }}>{t('rail.add')}</Text>
        </Tappable>
      </ScrollView>
    </View>
  );
  return (
    <Drawer
      ref={drawer}
      drawerWidth={Math.min(width * 0.86, 360)}
      edgeWidth={width * 0.7}
      minSwipeDistance={20}
      drawerBackgroundColor={c.deepCard}
      renderNavigationView={() => panel}
      keyboardDismissMode={DrawerKeyboardDismissMode.ON_DRAG}
      onDrawerOpen={() => setShown(true)}
      onDrawerClose={() => setShown(false)}
    >
      <View style={[styles.row, { borderBottomWidth: 1, borderBottomColor: c.softBorder }]}>
        <Tappable
          accessibilityRole="button"
          accessibilityLabel={title + ', ' + t('home.showServers')}
          accessibilityState={{ expanded: shown }}
          style={styles.trigger}
          onPress={() => {
            Keyboard.dismiss();
            drawer.current?.openDrawer();
          }}
        >
          <View>
            <AvatarTile
              c={c}
              hueKey={active}
              uri={icons.get(active)}
              size={36}
              radius={12}
              child={<Image source={fallbackIcon(current.kind)} style={{ width: 36, height: 36 }} />}
            />
            {alert && (
              <View
                style={[
                  styles.dot,
                  { position: 'absolute', right: -3, top: -3, backgroundColor: alert, borderColor: c.background },
                ]}
              />
            )}
          </View>
          <Text
            numberOfLines={1}
            style={{ flexShrink: 1, fontFamily: FONTS.titleStrong, color: c.text, fontSize: 18 }}
          >
            {title}
          </Text>
          <Icon name="pan-down" color={c.secondaryText} />
        </Tappable>
        {actions}
      </View>
      {children}
    </Drawer>
  );
}

const styles = StyleSheet.create({
  appIcon: { width: TILE, height: TILE, borderRadius: 15 },
  row: { flexDirection: 'row', alignItems: 'center', paddingHorizontal: 12, paddingVertical: 8 },
  trigger: { flex: 1, flexDirection: 'row', gap: 9, alignItems: 'center', minHeight: 46 },
  list: { paddingVertical: 12, gap: 10 },
  slot: { flexDirection: 'row', alignItems: 'center', gap: 12, paddingVertical: 10, paddingHorizontal: 16, borderRadius: 19 },
  activeMark: { position: 'absolute', start: 5, width: 4, height: 30, borderRadius: 2 },
  dot: { width: 14, height: 14, borderRadius: 7, borderWidth: 2 },
  add: { width: TILE, height: TILE, borderRadius: 15, alignItems: 'center', justifyContent: 'center' },
  plus: { fontFamily: FONTS.titleStrong, fontSize: 26, lineHeight: 30 },
});
