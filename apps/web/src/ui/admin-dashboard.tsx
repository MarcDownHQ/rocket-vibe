import { useEffect, useRef, useState, type ReactNode } from "react";
import type { AdminOverview } from "../protocol";
import { nt } from "../native-i18n";
import { newerVersion, uptime, uploadSize } from "../admin-format";
import { toast } from "../dom";
import { emailsPerMinute, quotaBytes, quotaUnits } from "../instance-limits";
import { ActionButton, IconButton, Symbol } from "./controls";
import { renderView } from "./portals";

interface Options {
  overview: AdminOverview;
  policy?: boolean;
  latest: Promise<string | undefined>;
  icon?: HTMLElement;
  valid(): boolean;
  refresh(): Promise<AdminOverview>;
  updatePolicy(value: boolean): Promise<boolean>;
  limits?: Limits;
  updateLimits(change: {
    upload_quota_bytes?: string;
    emails_per_minute?: number;
  }): Promise<Limits>;
  moderation(): void;
}
export interface Limits {
  upload_quota_bytes?: string;
  emails_per_minute?: number;
}
function LimitsCard({
  options,
  limits,
  setLimits,
}: {
  options: Options;
  limits: Limits;
  setLimits(value: Limits): void;
}) {
  const shown = quotaUnits(Number(limits.upload_quota_bytes ?? 0));
  const [quota, setQuota] = useState(String(shown.count));
  const [gib, setGib] = useState(shown.gib);
  const [emails, setEmails] = useState(String(limits.emails_per_minute ?? ""));
  const save = async (change: Parameters<Options["updateLimits"]>[0]) => {
    if (!options.valid()) return;
    try {
      const updated = await options.updateLimits(change);
      if (!options.valid()) return;
      setLimits(updated);
      if (updated.upload_quota_bytes !== undefined) {
        const units = quotaUnits(Number(updated.upload_quota_bytes));
        setQuota(String(units.count));
        setGib(units.gib);
      }
      if (updated.emails_per_minute !== undefined)
        setEmails(String(updated.emails_per_minute));
      toast(nt("admin.limit_saved"));
    } catch (error) {
      if (options.valid()) toast(error);
    }
  };
  return (
    <Card title={nt("admin.limits")} id="limits">
      {limits.upload_quota_bytes !== undefined && (
        <div className="action-row admin-limit">
          <div className="action-row-text">
            <span className="action-row-title">{nt("admin.upload_quota")}</span>
            <span className="action-row-subtitle">
              {nt("admin.upload_quota_hint")}
            </span>
          </div>
          <input
            className="pill-entry admin-limit-value"
            inputMode="numeric"
            aria-label={nt("admin.upload_quota")}
            value={quota}
            onChange={(event) => setQuota(event.currentTarget.value)}
          />
          <select
            className="pill-entry admin-limit-unit"
            aria-label={nt("admin.upload_quota")}
            value={gib ? "gib" : "mib"}
            onChange={(event) => setGib(event.currentTarget.value === "gib")}
          >
            <option value="mib">{nt("admin.unit_mib")}</option>
            <option value="gib">{nt("admin.unit_gib")}</option>
          </select>
          <ActionButton
            action={async () => {
              const bytes = quotaBytes(quota, gib);
              if (bytes === undefined) toast(nt("admin.upload_quota_invalid"));
              else await save({ upload_quota_bytes: bytes });
            }}
          >
            {nt("actions.save")}
          </ActionButton>
        </div>
      )}
      {limits.emails_per_minute !== undefined && (
        <div className="action-row admin-limit">
          <div className="action-row-text">
            <span className="action-row-title">
              {nt("admin.emails_per_minute")}
            </span>
            <span className="action-row-subtitle">
              {nt("admin.emails_per_minute_hint")}
            </span>
          </div>
          <input
            className="pill-entry admin-limit-value"
            inputMode="numeric"
            aria-label={nt("admin.emails_per_minute")}
            value={emails}
            onChange={(event) => setEmails(event.currentTarget.value)}
          />
          <ActionButton
            action={async () => {
              const count = emailsPerMinute(emails);
              if (count === undefined)
                toast(nt("admin.emails_per_minute_invalid"));
              else await save({ emails_per_minute: count });
            }}
          >
            {nt("actions.save")}
          </ActionButton>
        </div>
      )}
    </Card>
  );
}
function Value({
  title,
  value,
  presence,
  children,
  hint,
}: {
  title: string;
  value: string | number;
  presence?: string;
  children?: ReactNode;
  hint?: string;
}) {
  return (
    <div className="action-row">
      {presence && <span className={"presence " + presence} title={title} />}
      <div className="action-row-text">
        <span className="action-row-title">{title}</span>
      </div>
      <span className="admin-value" title={hint}>
        {value}
      </span>
      {children}
    </div>
  );
}
function Card({
  title,
  id,
  children,
  refresh,
}: {
  title: string;
  id: string;
  children: ReactNode;
  refresh?: () => Promise<void>;
}) {
  return (
    <div className="preferences-group" data-admin-card={id}>
      <h3 className="preferences-group-title">
        {title}
        {refresh && (
          <IconButton
            name="refresh"
            label={nt("admin.refresh_figures")}
            className="flat admin-refresh"
            action={refresh}
          />
        )}
      </h3>
      <div className="preferences-box">{children}</div>
    </div>
  );
}
function NativeIconCard({ node }: { node: HTMLElement }) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    host.current!.append(node);
    return () => node.remove();
  }, [node]);
  return <div ref={host} style={{ display: "contents" }} />;
}
function Dashboard({ options }: { options: Options }) {
  const [overview, setOverview] = useState(options.overview);
  const [policy, setPolicy] = useState(options.policy);
  const [limits, setLimits] = useState(options.limits);
  const [saving, setSaving] = useState(false);
  const [latest, setLatest] = useState<string>();
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    void options.latest.then((value) => {
      if (live.current && options.valid()) setLatest(value);
    });
    return () => {
      live.current = false;
    };
  }, [options]);
  const kinds = (title: string, id: string, values: AdminOverview["rooms"]) => (
    <Card title={title} id={id}>
      {(["total", "public", "private", "direct", "encrypted"] as const).map(
        (key) => (
          <Value key={key} title={nt("admin." + key)} value={values[key]} />
        ),
      )}
    </Card>
  );
  const elapsed = uptime(overview.started_at);
  const refresh = async () => {
    if (!options.valid()) return;
    const value = await options.refresh();
    if (live.current && options.valid()) setOverview(value);
  };
  const update = async (value: boolean) => {
    if (saving || !options.valid()) return;
    setSaving(true);
    try {
      const updated = await options.updatePolicy(value);
      if (live.current && options.valid()) setPolicy(updated);
    } catch (error) {
      if (live.current && options.valid()) toast(error);
    } finally {
      if (live.current) setSaving(false);
    }
  };
  return (
    <div className="admin-cards">
      <div className="admin-card-column">
        <Card title={nt("admin.deployment")} id="deployment" refresh={refresh}>
          <Value title={nt("admin.version")} value={overview.server_version}>
            {latest && (
              <span
                className={
                  "admin-update" +
                  (newerVersion(latest, overview.server_version)
                    ? " available"
                    : "")
                }
              >
                {newerVersion(latest, overview.server_version)
                  ? nt("admin.update_available", { version: latest })
                  : nt("admin.up_to_date")}
              </span>
            )}
          </Value>
          {elapsed !== undefined && (
            <Value title={nt("admin.uptime")} value={elapsed} />
          )}
          <Value
            title={nt("admin.database")}
            value={"PostgreSQL " + overview.postgres_version}
          />
          {overview.migration_version && (
            <Value
              title={nt("admin.migration")}
              value={overview.migration_version}
            />
          )}
          <Value
            title={nt("admin.instance")}
            value={
              overview.instance_id.length > 12
                ? overview.instance_id.slice(0, 12) + "…"
                : overview.instance_id
            }
            hint={overview.instance_id}
          >
            <IconButton
              name="copy"
              label={nt("actions.copy")}
              className="flat admin-copy"
              action={() => navigator.clipboard.writeText(overview.instance_id)}
            />
          </Value>
        </Card>
        {kinds(nt("admin.cat.rooms"), "rooms", overview.rooms)}
        <Card title={nt("admin.uploads")} id="uploads">
          <Value
            title={nt("admin.uploads_count")}
            value={overview.uploads.count}
          />
          <Value
            title={nt("admin.uploads_size")}
            value={uploadSize(overview.uploads.bytes)}
          />
        </Card>
        {policy !== undefined && (
          <Card title={nt("admin.bots")} id="bots">
            <label className="action-row toggle">
              <div className="action-row-text">
                <span className="action-row-title">
                  {nt("admin.user_bots")}
                </span>
                <span className="action-row-subtitle">
                  {nt("admin.user_bots_hint")}
                </span>
              </div>
              <input
                className="row-switch"
                type="checkbox"
                role="switch"
                aria-label={nt("admin.user_bots")}
                checked={policy}
                disabled={saving}
                onChange={(event) => {
                  void update(event.currentTarget.checked);
                }}
              />
            </label>
          </Card>
        )}
        {limits &&
          (limits.upload_quota_bytes !== undefined ||
            limits.emails_per_minute !== undefined) && (
            <LimitsCard
              options={options}
              limits={limits}
              setLimits={(value) => {
                if (live.current) setLimits(value);
              }}
            />
          )}
      </div>
      <div className="admin-card-column">
        <Card title={nt("admin.cat.users")} id="users">
          {(["total", "active", "deactivated", "admins"] as const).map(
            (key) => (
              <Value
                key={key}
                title={nt("admin." + key)}
                value={overview.users[key]}
              />
            ),
          )}
          {(["online", "away", "busy", "offline"] as const).map((key) => (
            <Value
              key={key}
              title={nt("presence." + key)}
              presence={key}
              value={overview.users[key]}
            />
          ))}
        </Card>
        {kinds(nt("admin.messages"), "messages", overview.messages)}
        <Card title={nt("admin.reports")} id="reports">
          <Value
            title={nt("admin.reported_messages")}
            value={overview.reports.messages}
          />
          <Value
            title={nt("admin.reported_users")}
            value={overview.reports.users}
          />
          <ActionButton
            className="action-row activatable admin-open-moderation"
            action={options.moderation}
          >
            <div className="action-row-text">
              <span className="action-row-title">
                {nt("admin.open_moderation")}
              </span>
            </div>
            <Symbol name="arrow" />
          </ActionButton>
        </Card>
        {options.icon && <NativeIconCard node={options.icon} />}
      </div>
    </div>
  );
}
export function adminDashboard(page: HTMLElement, options: Options): void {
  page.classList.add("admin-dashboard-page");
  renderView(page, <Dashboard options={options} />);
}
