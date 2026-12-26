import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import {
  configured,
  newAction,
  type CustomAction,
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
import { button, confirmationDialog, dialog, el } from "./dom";
import { entryRow, selectRow, switchRow } from "./preferences-controls";
import { actionRow, buttonRow, preferencesGroup } from "./sidebar";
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
function secretRow(title: string, value: string, set: (value: string) => void) {
  const row = entryRow(title, value, set);
  const input = row.querySelector("input")!;
  input.type = "password";
  input.autocomplete = "off";
  return row;
}
function clearSecret(box: HTMLElement) {
  const secret = box.querySelector<HTMLInputElement>("input[type=password]");
  if (secret) secret.value = "";
}
const statusLine = () => el("p", "preferences-group-status details-sub");
export function translationSettings(data: PersonalActions, page: HTMLElement) {
  const l = labels(language);
  let p = { ...(drafts.get(data) ?? data.prefs) };
  if (p.provider === "experimental" && !experimentalEnabled())
    p = defaults(language);
  const [group, box] = preferencesGroup(l.name, l.consent + " " + l.session);
  group.classList.add("translation-fields");
  const status = statusLine();
  const provider = selectRow(
    l.name,
    p.provider,
    Object.entries(providers)
      .filter(([id]) => id !== "experimental" || experimentalEnabled())
      .map(([id, title]) => [id, title || l.off] as const),
    (value) => {
      p = { ...defaults(p.target), provider: value as Provider };
      drafts.set(data, p);
      status.textContent = "";
      form();
    },
  );
  const save = buttonRow(
    l.save,
    () => {
      if (!valid(p)) {
        status.textContent = l.error;
        return;
      }
      drafts.delete(data);
      data.configure(configured(data.prefs, p));
      form();
      status.textContent = l.saved;
    },
    "suggested-action",
  );
  const edit = (key: "target" | "model" | "endpoint" | "key") => {
    return (value: string) => {
      if (key === "endpoint") {
        p.key = "";
        clearSecret(box);
      }
      p[key] = value;
      drafts.set(data, p);
      status.textContent = "";
    };
  };
  function form() {
    const rows: HTMLElement[] = [provider];
    if (p.provider !== "off") {
      rows.push(entryRow(l.target, p.target, edit("target")));
      if (p.provider === "experimental") rows.push(actionRow(l.experimental));
      else {
        if (p.provider !== "google")
          rows.push(entryRow(l.url, p.endpoint, edit("endpoint")));
        if (p.provider === "openai")
          rows.push(entryRow(l.model, p.model, edit("model")));
        rows.push(secretRow(l.key, p.key, edit("key")));
      }
    }
    for (const { room, source } of data.prefs.rules)
      rows.push(
        buttonRow(
          l.stop + " · " + room + " · " + source,
          () => {
            data.setRules(data.withRule(room).rules);
            form();
          },
          "destructive",
        ),
      );
    box.replaceChildren(...rows, save);
  }
  form();
  group.append(status);
  page.append(group);
  customSettings(data, page);
}

const actionDrafts = new WeakMap<PersonalActions, CustomAction>();
function customSettings(data: PersonalActions, page: HTMLElement) {
  const l = labels(language);
  let draft = actionDrafts.get(data) ?? newAction();
  const [group, box] = preferencesGroup(
    l.custom,
    l.actionConsent + " " + l.session,
  );
  group.classList.add("translation-fields");
  const status = statusLine();
  const add = buttonRow(
    l.add,
    () => {
      const actions = data.adding(draft);
      if (!actions) {
        status.textContent = l.actionError;
        return;
      }
      data.setActions(actions);
      actionDrafts.delete(data);
      draft = newAction();
      render();
      status.textContent = l.saved;
    },
    "suggested-action",
  );
  const edit = (key: "name" | "endpoint" | "key" | "model" | "instruction") => {
    return (value: string) => {
      if (key === "endpoint") {
        draft.key = "";
        clearSecret(box);
      }
      draft[key] = value;
      actionDrafts.set(data, draft);
      status.textContent = "";
    };
  };
  function render() {
    const rows: HTMLElement[] = [];
    for (const a of data.prefs.actions) {
      rows.push(actionRow(a.name, a.endpoint));
      for (const rule of a.rules)
        rows.push(
          buttonRow(
            [l.stopAction, rule.room, rule.contains]
              .filter(Boolean)
              .join(" · "),
            () => {
              data.setActions(data.trigger(a, rule.room));
              render();
            },
          ),
        );
      rows.push(
        buttonRow(
          l.remove + " · " + a.name,
          () => {
            data.setActions(data.removing(a));
            render();
          },
          "destructive",
        ),
      );
    }
    rows.push(
      entryRow(l.actionName, draft.name, edit("name")),
      switchRow(
        l.prompt,
        draft.prompt,
        (prompt) => {
          draft = { ...draft, prompt, endpoint: "", key: "" };
          actionDrafts.set(data, draft);
          render();
        },
        draft.prompt ? "" : l.httpHint,
      ),
      entryRow(
        draft.prompt ? l.url : l.address,
        draft.endpoint,
        edit("endpoint"),
      ),
    );
    if (draft.prompt) rows.push(entryRow(l.model, draft.model, edit("model")));
    rows.push(
      entryRow(l.instruction, draft.instruction, edit("instruction")),
      secretRow(l.key, draft.key, edit("key")),
    );
    box.replaceChildren(...rows, add);
  }
  render();
  group.append(status);
  page.append(group);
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
  const [expanded, expand] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const row =
      root.current?.closest(".message-row") ?? root.current?.parentElement;
    if (
      (!source &&
        !data.prefs.actions.some((a) =>
          a.rules.some((r) => r.room === message.room_id),
        )) ||
      !row ||
      !translatable(app, message)
    )
      return;
    const observer = new IntersectionObserver(([entry]) => {
      if (
        entry.isIntersecting &&
        document.visibilityState === "visible" &&
        app.personal === data &&
        translatable(app, message)
      )
        data.visible(words(message));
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
  }, [app, data, message, source, data.prefs.actions, message.text]);
  function trigger(a: CustomAction) {
    const [node, responses] = confirmationDialog(
      a.name + " · " + l.runHere,
      a.endpoint + " · " + l.actionNotice,
    );
    const input = el("input", "pill-entry");
    input.placeholder = l.filter;
    input.setAttribute("aria-label", l.filter);
    node.querySelector(".confirmation-message")!.append(input);
    responses.append(
      button(l.cancel, () => node.close(), "confirmation-cancel"),
      button(
        l.confirm,
        () => {
          if (app.personal === data && data.action(a.name) === a)
            data.setActions(data.trigger(a, m.room, input.value));
          node.close();
        },
        "suggested-action",
      ),
    );
  }
  function allow(from: string) {
    const [node, responses] = confirmationDialog(
      l.always + " · " + from + " → " + data.prefs.target,
      providers[data.prefs.provider] + " · " + l.notice,
    );
    responses.append(
      button(l.cancel, () => node.close(), "confirmation-cancel"),
      button(
        l.confirm,
        () => {
          if (app.personal === data)
            data.setRules(data.withRule(m.room, from).rules);
          node.close();
        },
        "suggested-action",
      ),
    );
  }
  return (
    <div ref={root} className="translation-result">
      {r && r.state !== "hidden" && (
        <>
          {r.state === "ready" ? (
            <>
              <div className="translation-text">
                <span dir="auto">{r.value.text}</span>
                <button
                  aria-expanded={expanded}
                  aria-label={l.name}
                  onClick={() => expand(!expanded)}
                >
                  …
                </button>
              </div>
              {expanded && (
                <>
                  <small>
                    {r.value.source} → {r.value.target} ·{" "}
                    {providers[data.prefs.provider]}
                  </small>
                  <button
                    onClick={() =>
                      void navigator.clipboard.writeText(r.value.text)
                    }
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
                    r.value.target === data.prefs.target &&
                    r.value.source !== r.value.target &&
                    languageCode(r.value.source) && (
                      <button onClick={() => allow(r.value.source)}>
                        {l.always} · {r.value.source}
                      </button>
                    )
                  )}
                  <button onClick={() => data.hide(m)}>{l.hide}</button>
                </>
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
          {r.state !== "ready" && (
            <button onClick={() => data.hide(m)}>{l.hide}</button>
          )}
        </>
      )}
      {data.prefs.actions.map((a) => {
        const result = data.result(m, a.name);
        if (!result || result.state === "hidden") return null;
        const active = a.rules.some((rule) => rule.room === m.room);
        return (
          <div key={a.name}>
            <small>{a.name}</small>
            {result.state === "custom" ? (
              <>
                <div dir="auto">{result.text}</div>
                <button
                  onClick={() =>
                    void navigator.clipboard.writeText(result.text)
                  }
                >
                  {l.copy}
                </button>
                <button
                  onClick={() =>
                    active
                      ? data.setActions(data.trigger(a, m.room))
                      : trigger(a)
                  }
                >
                  {active ? l.stopAction : l.runHere}
                </button>
              </>
            ) : result.state === "loading" ? (
              l.running
            ) : (
              <>
                {l.actionFailed}
                <button onClick={() => void data.runAction(m, a)}>
                  {l.retry}
                </button>
              </>
            )}
            <button onClick={() => data.hide(m, a.name)}>{l.hide}</button>
          </div>
        );
      })}
    </div>
  );
}

export function reviewDraft(app: App, thread: boolean) {
  const data = app.personal,
    prefs = data.prefs,
    room = app.room,
    root = app.root;
  const editor = thread ? app.threadComposer : app.composer;
  const original = editor.value;
  if (!room || !original.trim() || prefs.provider === "off") return;
  const current = () =>
    app.personal === data &&
    data.prefs === prefs &&
    app.room === room &&
    (!thread || app.root === root) &&
    app.model.rooms.has(room) &&
    !app.model.rooms.get(room)?.encrypted &&
    editor.isConnected &&
    !editor.disabled &&
    editor.value === original;
  if (!current()) return;
  const l = labels(language);
  const [node, body] = dialog(l.draft);
  body.classList.add("draft-translation");
  let active: AbortController | undefined;
  node.addEventListener("close", () => active?.abort(), { once: true });
  const valid = () => node.open && current();
  const code = el("input", "pill-entry");
  code.value = data.rule(room) || prefs.target;
  code.maxLength = 12;
  code.setAttribute("aria-label", l.target);
  const target = el("label", "action-row", l.target);
  target.append(code);
  const output = el("div", "draft-translation-output");
  const section = (title: string, text: string) => {
    const value = el("p", "", text);
    value.dir = "auto";
    return [el("strong", "", title), value];
  };
  const preview = button(l.translate, async () => {
    code.disabled = true;
    output.replaceChildren(l.loading);
    const cancel = new AbortController();
    active = cancel;
    const timeout = setTimeout(() => cancel.abort(), 40000);
    try {
      const { forward, back } = await data.reviewDraft(
        original,
        code.value,
        cancel.signal,
        valid,
      );
      const use = button(
        l.use,
        () => {
          if (!valid()) return;
          node.close();
          editor.setRangeText(forward.text, 0, original.length, "end");
          editor.dispatchEvent(new Event("input", { bubbles: true }));
          editor.focus();
        },
        "suggested-action",
      );
      output.replaceChildren(
        ...section(forward.source + " → " + forward.target, forward.text),
        ...section(
          l.back + " · " + forward.target + " → " + forward.source,
          back.text,
        ),
        use,
      );
    } catch {
      output.replaceChildren(l.unverified);
    } finally {
      clearTimeout(timeout);
      code.disabled = false;
    }
  });
  code.oninput = () => output.replaceChildren();
  target.append(preview);
  body.append(
    el("p", "details-sub", providers[prefs.provider] + " · " + l.review),
    target,
    ...section(l.original, original),
    output,
  );
}
