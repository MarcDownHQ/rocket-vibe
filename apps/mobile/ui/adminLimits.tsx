/**
 * The administration Dashboard's Limits card, on Vibez: the upload quota
 * per account in MiB or GiB and the instance's e-mails per minute, each
 * checked before it is sent and saved on its own. Shown when
 * `ProviderAdmin.instanceLimits` answers at least one of them.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { StyleSheet, Text, TextInput, View } from 'react-native';

import type { ProviderAdmin } from '../lib/admin.ts';
import { emailsPerMinute, quotaBytes, quotaUnits, type InstanceLimits, type InstanceLimitsChange } from '../lib/instanceLimits.ts';
import { AdminCard, ItemAction, useAdminError } from './adminKit.tsx';
import { useT } from './i18n.ts';
import type { TranslationKey } from './messages.ts';
import { notify } from './toast.tsx';
import { type Colors, FONTS } from './theme.ts';

export function LimitsSetting({ c, admin }: { c: Colors; admin: ProviderAdmin }) {
  const t = useT();
  const describe = useAdminError();
  const [limits, setLimits] = useState<InstanceLimits | null>(null);
  const [quota, setQuota] = useState('');
  const [gib, setGib] = useState(true);
  const [emails, setEmails] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<TranslationKey | null>(null);
  const alive = useRef(true);
  const show = useCallback((value: InstanceLimits) => {
    setLimits(value);
    if (value.uploadQuotaBytes !== null) {
      const units = quotaUnits(value.uploadQuotaBytes);
      setQuota(String(units.count));
      setGib(units.gib);
    }
    if (value.emailsPerMinute !== null) setEmails(String(value.emailsPerMinute));
  }, []);
  useEffect(() => {
    alive.current = true;
    admin.instanceLimits?.().then(
      (value) => { if (alive.current && value !== null) show(value); },
      (e: unknown) => { if (alive.current) setError(describe(e)); },
    );
    return () => {
      alive.current = false;
    };
  }, [admin, describe, show]);
  const save = (change: InstanceLimitsChange | null, refused: TranslationKey) => {
    if (busy || admin.setInstanceLimits === undefined) return;
    if (change === null) {
      setError(refused);
      return;
    }
    setBusy(true);
    setError(null);
    admin.setInstanceLimits(change).then(
      (value) => {
        if (!alive.current) return;
        show(value);
        notify(t('admin.limitSaved'));
      },
      (e: unknown) => { if (alive.current) setError(describe(e)); },
    ).finally(() => { if (alive.current) setBusy(false); });
  };
  if (limits === null && error === null) return null;
  if (limits !== null && limits.uploadQuotaBytes === null && limits.emailsPerMinute === null && error === null) return null;
  const field = [styles.field, { color: c.text, backgroundColor: c.deepCard, borderColor: c.border }];
  return (
    <AdminCard c={c} title={t('admin.limits')}>
      {limits?.uploadQuotaBytes != null && (
        <View style={styles.setting}>
          <Text style={[styles.label, { color: c.text }]}>{t('admin.uploadQuota')}</Text>
          <View style={styles.line}>
            <TextInput
              value={quota}
              onChangeText={setQuota}
              keyboardType="number-pad"
              accessibilityLabel={t('admin.uploadQuota')}
              editable={!busy}
              style={field}
            />
            {([false, true] as const).map((unit) => (
              <ItemAction
                key={String(unit)}
                c={c}
                label={t(unit ? 'admin.unitGib' : 'admin.unitMib')}
                disabled={busy || gib === unit}
                onPress={() => setGib(unit)}
              />
            ))}
            <ItemAction
              c={c}
              label={t('common.save')}
              disabled={busy}
              onPress={() => {
                const bytes = quotaBytes(quota, gib);
                save(bytes === null ? null : { uploadQuotaBytes: bytes }, 'admin.uploadQuotaInvalid');
              }}
            />
          </View>
          <Text style={[styles.help, { color: c.dimmed }]}>{t('admin.uploadQuotaHint')}</Text>
        </View>
      )}
      {limits?.emailsPerMinute != null && (
        <View style={styles.setting}>
          <Text style={[styles.label, { color: c.text }]}>{t('admin.emailsPerMinute')}</Text>
          <View style={styles.line}>
            <TextInput
              value={emails}
              onChangeText={setEmails}
              keyboardType="number-pad"
              accessibilityLabel={t('admin.emailsPerMinute')}
              editable={!busy}
              style={field}
            />
            <ItemAction
              c={c}
              label={t('common.save')}
              disabled={busy}
              onPress={() => {
                const count = emailsPerMinute(emails);
                save(count === null ? null : { emailsPerMinute: count }, 'admin.emailsPerMinuteInvalid');
              }}
            />
          </View>
          <Text style={[styles.help, { color: c.dimmed }]}>{t('admin.emailsPerMinuteHint')}</Text>
        </View>
      )}
      {error !== null && <Text style={[styles.error, { color: c.errorText }]}>{t(error)}</Text>}
    </AdminCard>
  );
}

const styles = StyleSheet.create({
  setting: { gap: 8 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  label: { fontFamily: FONTS.bodyBold, fontSize: 14 },
  field: { width: 88, borderWidth: 1, borderRadius: 10, paddingHorizontal: 10, paddingVertical: 6, fontFamily: FONTS.body, fontSize: 14, textAlign: 'right' },
  help: { fontFamily: FONTS.body, fontSize: 12.5, lineHeight: 17 },
  error: { fontFamily: FONTS.bodyBold, fontSize: 13.5 },
});
