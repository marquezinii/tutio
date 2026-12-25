<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { modal } from "#lib/a11y.ts";
  import { closeOnBack } from "#lib/back.ts";
  import { pinInput, pinReady } from "#lib/pin.ts";
  import { answerPin, pinPrompt } from "#lib/pin.svelte.ts";
  import { isDesktopApp } from "#lib/platform.ts";
  import Avatar from "./Avatar.svelte";

  // Asks the PIN of the profile being chosen (lib/pin.svelte.ts); the backend checks it and
  // pauses after five wrong ones, and this shows what it answered.
  let pin = $state("");
  let busy = $state(false);
  let now = $state(Date.now());

  const profile = $derived(pinPrompt.profile);
  $effect(() => {
    if (profile) return closeOnBack(() => answerPin(null));
  });
  const note = $derived(pinPrompt.note);
  const waitLeft = $derived(note?.kind === "wait" ? Math.max(0, Math.ceil((pinPrompt.at + note.seconds * 1000 - now) / 1000)) : 0);

  // A new answer from the backend: the field empties for the next try.
  $effect(() => {
    void pinPrompt.at;
    pin = "";
    busy = false;
  });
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
      <h2 id="pin-title">{pinPrompt.grownUp ? t("kids.exitTitle") : t("pin.title", { name: profile.name })}</h2>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="field"
        type="password"
        inputmode="numeric"
        autocomplete="off"
        maxlength="6"
        aria-label={t("pin.label")}
        aria-describedby="pin-note"
        autofocus
        disabled={waitLeft > 0}
        value={pin}
        oninput={(e) => (pin = e.currentTarget.value = pinInput(e.currentTarget.value))}
      />
      <p id="pin-note" class:err={note?.kind !== "required"} role={note?.kind === "required" ? undefined : "alert"}>
        {#if waitLeft > 0}
          {t("pin.wait", { seconds: waitLeft })}
        {:else if note?.kind === "wrong"}
          {t("pin.wrong")}
        {:else}
          {t("pin.hint")}
        {/if}
      </p>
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
  p.err {
    color: var(--danger);
  }
  .actions {
    display: flex;
    gap: 10px;
  }
</style>
