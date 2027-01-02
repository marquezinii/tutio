<script lang="ts">
  import { locale, t } from "#lib/i18n/index.svelte.ts";
  import { modal } from "#lib/a11y.ts";
  import { accountPage } from "#lib/accountPage.ts";
  import { api, listen } from "#lib/api.ts";
  import { closeOnBack } from "#lib/back.ts";
  import { exitNumbers, pinInput, pinReady } from "#lib/pin.ts";
  import { answerPin, pinPrompt } from "#lib/pin.svelte.ts";
  import { isDesktopApp } from "#lib/platform.ts";
  import { isKids } from "#lib/session.svelte.ts";
  import Avatar from "./Avatar.svelte";

  // Asks the PIN of the profile being chosen (lib/pin.svelte.ts); the backend checks it and
  // pauses after five wrong ones, and this shows what it answered. Out of a kids profile with no PIN
  // to ask, it asks for four numbers written out and checks them here.
  let pin = $state("");
  let busy = $state(false);
  let now = $state(Date.now());
  let field = $state<HTMLInputElement>();

  const profile = $derived(pinPrompt.profile);
  $effect(() => {
    if (profile) return closeOnBack(() => answerPin(null));
  });
  const note = $derived(pinPrompt.note);
  const byNumbers = $derived(note?.kind === "grownUp");
  let numbers = $state<number[]>([]);
  let missed = $state(0);
  const written = $derived(numbers.map((n) => t("kids.exitDigits").split(" ")[n - 1]).join(", "));
  const waitLeft = $derived(note?.kind === "wait" ? Math.max(0, Math.ceil((pinPrompt.at + note.seconds * 1000 - now) / 1000)) : 0);

  // A new answer from the backend: the field empties for the next try, and has the focus again
  // whichever button sent the last one.
  $effect(() => {
    void pinPrompt.at;
    pin = "";
    busy = false;
    missed = 0;
    numbers = exitNumbers();
    field?.focus({ preventScroll: true });
  });

  // Another PIN, or none any more, came from the account's page: the backend says what holds now.
  $effect(() => {
    if (!profile || byNumbers) return;
    const off = listen("sync-changed", () => {
      if (!pin && !busy) answerPin("");
    });
    return () => void off.then((f) => f());
  });
  // A child is told who changes a PIN, and given no way there (R-PROF-10).
  const child = $derived(pinPrompt.grownUp || isKids());
  // This has been here since the app opened: a pause counts from the answer, not from then.
  $effect.pre(() => {
    void pinPrompt.at;
    now = Date.now();
  });

  $effect(() => {
    if (!waitLeft) return;
    const timer = setInterval(() => (now = Date.now()), 500);
    return () => clearInterval(timer);
  });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!pinReady(pin) || waitLeft || busy) return;
    if (byNumbers && pin !== numbers.join("")) {
      // Others each time: what was read out once doesn't open it later.
      pin = "";
      missed += 1;
      numbers = exitNumbers();
      return field?.focus({ preventScroll: true });
    }
    busy = true;
    answerPin(pin);
  }
</script>

{#if profile}
  <!-- Opens over another dialog ("Who's watching?"): kept out of that one's inert cover. -->
  <div class="scrim" class:windowed={isDesktopApp} data-modal-keep>
    <div class="pin" role="dialog" aria-modal="true" aria-labelledby="pin-title" use:modal={{ onEscape: () => answerPin(null) }}>
    <form onsubmit={submit}>
      <Avatar name={profile.name} color={profile.color} avatar={profile.avatar} size={72} />
      <h2 id="pin-title">{byNumbers ? t("kids.exitHelp") : pinPrompt.grownUp ? (profile.locked ? t("kids.exitAsk", { name: profile.name }) : t("kids.exitTitle")) : t("pin.title", { name: profile.name })}</h2>
      {#if byNumbers}
        {#key missed}
          <div id="pin-numbers" class="numbers" role={missed ? "alert" : undefined}>
            <p class={{ err: missed > 0 }}>{t(missed ? "kids.exitAgain" : "kids.exitType")}</p>
            <b>{written}</b>
          </div>
        {/key}
      {/if}
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="field"
        type={byNumbers ? "text" : "password"}
        inputmode="numeric"
        autocomplete="off"
        maxlength={byNumbers ? 4 : 6}
        aria-label={t(byNumbers ? "kids.exitLabel" : "pin.label")}
        aria-describedby={byNumbers ? "pin-numbers" : "pin-note"}
        autofocus
        bind:this={field}
        readonly={waitLeft > 0}
        aria-disabled={waitLeft > 0}
        value={pin}
        oninput={(e) => (pin = e.currentTarget.value = pinInput(e.currentTarget.value))}
      />
      <!-- Each answer is said again, also the same one twice; a pause once, not every second. -->
      {#if !byNumbers}
        {#key pinPrompt.at}
          <p id="pin-note" class:err={note?.kind !== "required"} role={note?.kind === "required" ? undefined : "alert"}>
            {#if note?.kind === "wait" && waitLeft > 0}
              <span class="said">{t("pin.wait", { seconds: note.seconds })}</span>
              <span aria-hidden="true">{t("pin.wait", { seconds: waitLeft })}</span>
            {:else if note?.kind === "wrong"}
              {t("pin.wrong")}
            {:else}
              {t("pin.hint")}
            {/if}
          </p>
        {/key}
      {/if}
      {#if note && !byNumbers && note.kind !== "required"}
        <p class="forgot">
          {t("pin.forgot")}
          {#if !child}
            <button type="button" class="link" onclick={() => api.openLink(accountPage(locale())).catch(() => {})}>{t("profile.account")}</button>
          {/if}
        </p>
      {/if}
      <div class="actions">
        <button type="button" class="btn" onclick={() => answerPin(null)}>{t("pin.cancel")}</button>
        <button class="btn primary" disabled={!pinReady(pin) || waitLeft > 0 || busy}>{t("pin.open")}</button>
      </div>
    </form>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    place-items: center;
    padding: var(--gutter);
    background: rgba(5, 7, 12, 0.78);
  }
  /* The Windows app: below the bar, which has the window's own buttons. */
  .windowed {
    top: var(--topbar-h);
  }
  .pin {
    width: min(360px, 100%);
    padding: 28px 24px;
    border-radius: 18px;
    background: var(--ink-2);
  }
  form {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    text-align: center;
  }
  h2 {
    margin: 4px 0 0;
    font-size: 20px;
  }
  input {
    width: 12ch;
    text-align: center;
    font-size: 26px;
    letter-spacing: 0.4em;
  }
  p {
    margin: 0;
    min-height: 1.4em;
    color: var(--slate-2);
    font-size: 14px;
  }
  .numbers b {
    display: block;
    margin-top: 6px;
    font-size: 18px;
  }
  p.err {
    color: var(--danger);
  }
  input:read-only {
    opacity: 0.55;
  }
  .said {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .forgot {
    font-size: 13px;
    line-height: 1.45;
  }
  .link {
    color: var(--snow);
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .actions {
    display: flex;
    gap: 10px;
  }
</style>
