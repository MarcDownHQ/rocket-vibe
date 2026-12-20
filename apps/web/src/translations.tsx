import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import {
  configured,
  defaults,
  PersonalActions,
  providers,
  valid,
  languageCode,
  type Provider,
  type Preferences,
} from "../../../packages/message-actions/src/translation.ts";
import { labels } from "../../../packages/message-actions/src/labels.ts";
import { experimentalEnabled } from "./experimental";
import { language } from "./i18n";
import { button, dialog, el } from "./dom";
import { useApp } from "./ui/context";
import type { Message } from "./protocol";
import type { App } from "./app";

export function webActions() {
  return new PersonalActions(
    defaults(language),
    async (url, params) => {
      const response = await fetch(url, {
        ...params,
        method: "POST",
        credentials: "omit",
        cache: "no-store",
        redirect: "error",
        referrerPolicy: "no-referrer",
      });
      if (!response.ok) throw Error("Translation failed");
      return response.json();
    },
    experimentalEnabled,
  );
}
const drafts = new WeakMap<PersonalActions, Preferences>();
export function translationSettings(data: PersonalActions, page: HTMLElement) {
  const l = labels(language);
  let p = { ...(drafts.get(data) ?? data.prefs) };
  const select = el("select", "row-select");
  select.setAttribute("aria-label", l.name);
  for (const [id, title] of Object.entries(providers))
    if (id !== "experimental" || experimentalEnabled())
      select.append(new Option(title || l.off, id));
  if (p.provider === "experimental" && !experimentalEnabled())
    p = defaults(language);
  select.value = p.provider;
  const fields = el("div", "translation-fields");
  const status = el("p", "details-sub");
  function form() {
    fields.replaceChildren();
    function field(
      label: string,
      key: "target" | "model" | "endpoint" | "key",
    ) {
      const input = el("input");
      input.type = key === "key" ? "password" : "text";
      input.value = p[key];
      input.autocomplete = "off";
      input.addEventListener("input", () => {
        if (key === "endpoint") {
          p.key = "";
          const secret = fields.querySelector<HTMLInputElement>(
            "input[type=password]",
          );
          if (secret) secret.value = "";
        }
        p[key] = input.value;
        drafts.set(data, p);
        status.textContent = "";
      });
      const row = el("label", "", label);
      row.append(input);
      fields.append(row);
    }
    if (p.provider !== "off") {
      field(l.target, "target");
      if (p.provider === "experimental") {
        fields.append(el("p", "details-sub", l.experimental));
        return;
      }
      if (p.provider !== "google") field(l.url, "endpoint");
      if (p.provider === "openai") field(l.model, "model");
      field(l.key, "key");
    }
  }
  select.onchange = () => {
    p = { ...defaults(p.target), provider: select.value as Provider };
    drafts.set(data, p);
    status.textContent = "";
    form();
  };
  form();
  const rules = el("div");
  function showRules() {
    rules.replaceChildren(
      ...data.prefs.rules.map(({ room, source }) =>
        button(l.stop + " · " + room + " · " + source, () => {
          data.setRules(data.withRule(room).rules);
          showRules();
        }),
      ),
    );
  }
  showRules();
  page.append(
    el("h3", "", l.name),
    el("p", "details-sub", l.consent + " " + l.session),
    select,
    fields,
    button(
      l.save,
      () => {
        if (!valid(p)) {
          status.textContent = l.error;
          return;
        }
        drafts.delete(data);
        data.configure(configured(data.prefs, p));
        showRules();
        status.textContent = l.saved;
      },
      "suggested",
    ),
    status,
    rules,
  );
}
export function translatable(app: App, m: Message) {
  const room = app.model.rooms.get(m.room_id);
  return (
    !!room &&
    !room.encrypted &&
    !m.system &&
    !m.deleted &&
    !m.social &&
    !m.form &&
    !!m.text.trim()
  );
}
export const words = (m: Message) => ({
  room: m.room_id,
  id: m.id,
  text: m.text,
});
export function InlineTranslation({ message }: { message: Message }) {
  const app = useApp(),
    data = app.personal;
  useSyncExternalStore(data.subscribe, data.snapshot);
  const l = labels(language),
    m = words(message),
    r = data.result(m),
    source = data.rule(m.room);
  const [target, set] = useState<string>();
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const row =
      root.current?.closest(".message-row") ?? root.current?.parentElement;
    if (!source || !row || !translatable(app, message)) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (
        entry.isIntersecting &&
        document.visibilityState === "visible" &&
        app.personal === data &&
        translatable(app, message)
      )
        void data.run(words(message), true);
    });
    const observe = () => {
      observer.disconnect();
      observer.observe(row);
    };
    observe();
    document.addEventListener("visibilitychange", observe);
    return () => {
      document.removeEventListener("visibilitychange", observe);
      observer.disconnect();
    };
  }, [app, data, message, source]);
  function allow(from: string) {
    const [node, body] = dialog(
      l.always + " · " + from + " → " + data.prefs.target,
    );
    body.append(
      el("p", "", l.notice),
      button(l.cancel, () => node.close()),
      button(
        l.confirm,
        () => {
          if (app.personal === data)
            data.setRules(data.withRule(m.room, from).rules);
          node.close();
        },
        "suggested",
      ),
    );
  }
  return (
    <div ref={root} className="translation-result">
      {r && r.state !== "hidden" && (
        <>
          {r.state === "ready" ? (
            <>
              <small>
                {r.value.source} → {r.value.target} ·{" "}
                {providers[data.prefs.provider]}
              </small>
              <div dir="auto">{r.value.text}</div>
              <button
                onClick={() => void navigator.clipboard.writeText(r.value.text)}
              >
                {l.copy}
              </button>
              <button
                onClick={() =>
                  set(target === undefined ? r.value.target : undefined)
                }
              >
                {l.change}
              </button>
              {target !== undefined && (
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (target && languageCode(target)) {
                      void data.run(m, false, target);
                      set(undefined);
                    }
                  }}
                >
                  <input
                    aria-label={l.target}
                    value={target}
                    onChange={(e) => set(e.target.value)}
                  />
                  <button>{l.translate}</button>
                </form>
              )}
              {source ? (
                <button
                  onClick={() => data.setRules(data.withRule(m.room).rules)}
                >
                  {l.stop}
                </button>
              ) : (
                data.prefs.provider !== "experimental" &&
                r.value.target === data.prefs.target &&
                r.value.source !== r.value.target &&
                languageCode(r.value.source) && (
                  <button onClick={() => allow(r.value.source)}>
                    {l.always} · {r.value.source}
                  </button>
                )
              )}
            </>
          ) : r.state === "loading" ? (
            l.loading
          ) : (
            <>
              {l.failed}
              <button onClick={() => void data.run(m)}>{l.retry}</button>
            </>
          )}
          <button onClick={() => data.hide(m)}>{l.hide}</button>
        </>
      )}
    </div>
  );
}
