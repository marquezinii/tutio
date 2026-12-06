<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";

  let version = $state("");
  $effect(() => {
    getVersion().then((v) => (version = v));
  });
</script>

<div class="settings">
  <h1>Ajustes</h1>

  <section class="about">
    <img src="/brand/mark-dark-bg.png" alt="" width="56" />
    <div>
      <h2>Tutio {version}</h2>
      <p class="muted">Media center open source, leve e compatível com addons do Stremio.</p>
      <p class="muted small">
        Licença GPL-3.0-or-later. O Tutio não hospeda nem distribui conteúdo; os addons instalados são de
        responsabilidade de quem os instala.
      </p>
    </div>
  </section>

  <section>
    <h2>Atalhos do player</h2>
    <dl>
      <dt>Espaço / K</dt><dd>Pausar / continuar</dd>
      <dt>← / →</dt><dd>Voltar / avançar 10 s (Shift: 60 s)</dd>
      <dt>↑ / ↓</dt><dd>Volume</dd>
      <dt>M</dt><dd>Mudo</dd>
      <dt>F / duplo clique</dt><dd>Tela cheia</dd>
      <dt>Esc</dt><dd>Sair da tela cheia / fechar player</dd>
    </dl>
  </section>
</div>

<style>
  .settings {
    padding: 28px 40px 40px;
    max-width: 820px;
  }
  h1 {
    font-size: 28px;
    margin-bottom: 22px;
  }
  h2 {
    font-size: 18px;
  }
  section {
    padding: 20px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    margin-bottom: 16px;
  }
  .about {
    display: flex;
    gap: 18px;
    align-items: flex-start;
  }
  .about p {
    margin: 6px 0 0;
  }
  .small {
    font-size: 12.5px;
  }
  dl {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 8px 16px;
    margin: 14px 0 0;
  }
  dt {
    font-weight: 650;
  }
  dd {
    margin: 0;
    color: var(--slate-2);
  }
</style>
