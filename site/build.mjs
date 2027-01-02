// Builds tutio.online into site/dist: Portuguese at /, English at /en/.
// Run: node site/build.mjs   (deploy: pnpm wrangler deploy, the pinned wrangler run in site/)
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { HELP } from "./src/help.mjs";

const root = dirname(fileURLToPath(import.meta.url));
const dist = join(root, "dist");

// The page's one script. The header gets its hairline once the page scrolls; the version comes
// from the live update feed; the first button is the one for the visitor's device (no app for it,
// like a Mac, Linux or iPhone, or one on pause, like Android's: Tutio in the browser); the source demo
// plays once when it comes into view (its markup is the end state, so without JS or with
// reduced motion the page shows that).
const INLINE_SCRIPT = `
  const bar = document.querySelector(".top");
  addEventListener("scroll", () => bar.classList.toggle("scrolled", scrollY > 8), { passive: true });
  const v = document.querySelector("[data-version]");
  if (v) fetch("/latest.json?site").then((r) => r.json()).then((j) => { v.textContent = v.dataset.version + " " + j.version; }).catch(() => {});
  const ua = navigator.userAgent;
  const os = /Android/i.test(ua) ? "android" : /Windows NT/i.test(ua) ? "windows" : "other";
  document.documentElement.dataset.os = os;
  if (document.documentElement.lang === "pt-BR" && !navigator.languages.some((l) => /^pt/i.test(l))) document.documentElement.dataset.foreign = "";
  if (os !== "windows") {
    for (const a of document.querySelectorAll("a[data-dl]")) {
      a.href = a.dataset.web;
      a.textContent = a.dataset.webLabel;
    }
  }
  const menu = document.querySelector(".menu");
  menu.addEventListener("click", (e) => { if (e.target.closest("a")) menu.open = false; });
  menu.addEventListener("keydown", (e) => { if (e.key === "Escape" && menu.open) { menu.open = false; menu.querySelector("summary").focus(); } });
  addEventListener("click", (e) => { if (!menu.contains(e.target)) menu.open = false; });
  const demo = document.querySelector(".demo");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  if (demo && "IntersectionObserver" in window && !still.matches) {
    const rows = [...demo.querySelectorAll(".src")];
    const steps = [...document.querySelectorAll(".phases li")];
    const count = demo.querySelector("[data-count]");
    const replay = document.querySelector(".replay");
    let timers = [];
    const at = (ms, fn) => timers.push(setTimeout(fn, ms));
    const step = (i) => steps.forEach((s, j) => s.classList.toggle("on", j === i));
    const arm = () => {
      timers.forEach(clearTimeout);
      timers = [];
      demo.classList.add("armed");
      demo.classList.remove("ranked", "lit");
      rows.forEach((r) => { r.style.setProperty("--slot", r.dataset.arrive); r.dataset.state = ""; r.classList.remove("in"); });
      count.textContent = "0";
      step(-1);
    };
    const run = () => {
      arm();
      replay.hidden = true;
      step(0);
      [...rows].sort((a, b) => a.dataset.arrive - b.dataset.arrive).forEach((r, i) => at(250 + [0, 320, 900, 1150, 1700][i], () => { r.classList.add("in"); count.textContent = String(i + 1); }));
      at(2500, () => { step(1); demo.classList.add("ranked"); rows.forEach((r) => r.style.setProperty("--slot", r.dataset.slot)); });
      const first = rows.find((r) => r.dataset.slot === "0");
      const second = rows.find((r) => r.dataset.slot === "1");
      at(3700, () => { step(2); first.dataset.state = "trying"; });
      at(5300, () => { first.dataset.state = "failed"; second.dataset.state = "trying"; });
      at(6400, () => { second.dataset.state = "playing"; demo.classList.add("lit"); });
      at(7000, () => { replay.hidden = false; });
    };
    arm();
    new IntersectionObserver((entries, io) => {
      if (entries.some((e) => e.isIntersecting)) { io.disconnect(); run(); }
    }, { threshold: 0.45 }).observe(demo);
    replay.addEventListener("click", run);
  }
  const toc = [...document.querySelectorAll(".toc a")];
  if (toc.length && "IntersectionObserver" in window) {
    const spy = new IntersectionObserver((entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        toc.forEach((a) => a.toggleAttribute("aria-current", a.hash === "#" + e.target.id));
        toc.find((a) => a.hasAttribute("aria-current"))?.setAttribute("aria-current", "location");
      }
    }, { rootMargin: "-15% 0px -75% 0px" });
    document.querySelectorAll(".help-body section").forEach((s) => spy.observe(s));
  }
`;
const SCRIPT_HASH = `sha256-${createHash("sha256").update(INLINE_SCRIPT).digest("base64")}`;
const SITE = "https://tutio.online";
const GITHUB = "https://github.com/marquezinii/tutio";
// The same address as link text.
const GITHUB_TEXT = GITHUB.replace("https://", "");
const CONTACT = "contact@tutio.online";
/** Tutio in the browser (apps/web): the same host as the account page. */
const WEB_APP = "https://app.tutio.online/";
// When each text last changed: one can change without the other.
const UPDATED = {
  privacy: { "pt-BR": "26 de dezembro de 2026", en: "December 26, 2026" },
  terms: { "pt-BR": "20 de dezembro de 2026", en: "December 20, 2026" },
};

const L = {
  "pt-BR": {
    base: "/",
    other: { href: "/en/", label: "English", lang: "en" },
    title: "Tutio: filmes e séries dos seus addons, no Windows e no navegador",
    description:
      "O Tutio junta filmes e séries dos seus addons num app leve e bonito para Windows, ou direto no navegador, no computador e no celular. Escolhe a melhor fonte sozinho, tem um perfil para cada pessoa e não tem anúncios. Grátis e de código aberto.",
    nav: { features: "Recursos", start: "Como começar", faq: "Perguntas", download: "Baixar", account: "Minha conta", web: "Abrir no navegador", open: "Abrir", menu: "Menu" },
    skip: "Pular para o conteúdo",
    h1: ["Configure uma vez.", "Depois é só apertar Assistir."],
    lead: "O Tutio é um app grátis e leve para ver filmes e séries dos seus addons, os mesmos do Stremio. Ele escolhe a melhor fonte sozinho, troca quando uma falha e leva os seus addons para os aparelhos da família inteira. Sem um anúncio sequer.",
    download: "Baixar para Windows",
    android: "Baixar para Android",
    web: "Abrir no navegador",
    meta: `Grátis e de <a href="${GITHUB}">código aberto</a>, para Windows 10 e 11 (64 bits). No celular, use no navegador.`,
    howToInstall: "Como instalar",
    version: "Versão",
    demo: {
      label: "Fontes encontradas",
      pref: "Você pediu 1080p com áudio em português",
      phases: [
        "Pergunta a todos os seus addons ao mesmo tempo.",
        "Dá uma nota a cada fonte: se é o episódio certo, a qualidade, o idioma e como ela já se saiu neste aparelho.",
        "Começa pela melhor. Se ela falhar, passa para a próxima sem perguntar e anota a falha.",
      ],
      sources: [
        // [quality, what it is, addon, size, arrival order]; listed in the order the score puts them.
        ["1080p", "Dublado", "Addon B", "2,1 GB", 2],
        ["1080p", "Dublado", "Addon A", "2,4 GB", 4],
        ["4K", "Legendado", "Addon C", "14 GB", 0],
        ["720p", "Dublado", "Addon A", "900 MB", 1],
        ["1080p", "Gravação de cinema", "Addon C", "1,6 GB", 3],
      ],
      trying: "Tentando…",
      failed: "Não respondeu",
      playing: "Tocando",
      replay: "Ver de novo",
      note: "Ilustração do modo automático. As fontes vêm sempre dos addons que você instalou.",
    },
    start: {
      title: "Comece em três passos",
      steps: [
        {
          h: "Baixe, ou abra no navegador",
          p: "Não precisa de conta. O idioma segue o do aparelho e o primeiro perfil já vem pronto.",
        },
        {
          h: "Traga seus addons",
          p: 'Addons são serviços de outras pessoas que dizem ao Tutio o que existe e de onde tocar. O Tutio não tem filmes nem séries próprios: já vem com capas e legendas, mas só toca depois que você adiciona os seus. Importe os que usa no Stremio ou no Nuvio, ou cole o endereço de um addon. Não tem nenhum? Em Addons, no app, há uma lista de gratuitos, com filmes em domínio público. <a href="/ajuda#instalar-addon">Ver passo a passo</a>.',
        },
        {
          h: "Aperte Assistir",
          p: "O modo automático cuida da fonte. Quer a família junto? Crie uma conta grátis e entre nela em cada aparelho: perfis, addons e progresso chegam sozinhos.",
        },
      ],
      windows: { name: "Windows", req: "Windows 10 e 11, 64 bits", tip: 'Se o Windows avisar que o app é desconhecido, clique em "Mais informações" e em "Executar assim mesmo".' },
      androidCard: { name: "Android", req: "Android 7 ou mais novo, em pausa", tip: 'O app está em pausa: dá para baixar e usar, mas por enquanto ele não recebe novidades. Ele não está na Play Store. Abra o arquivo baixado; se o celular bloquear, toque em "Configurações", ative "Permitir desta fonte" e volte.' },
      webCard: { name: "Navegador", req: "Nada para instalar, melhor no Chrome e no Edge", tip: "Para o celular, o Mac, o Linux ou um computador que não é seu. Toca links diretos nos formatos que o navegador entende; torrents e formatos como HEVC e DTS só tocam no app." },
      next: "Linux é o próximo. TV está nos planos.",
    },
    shotAlt: "Tela inicial do Tutio, com um filme em destaque e a fileira Continuar assistindo",
    features: [
      {
        h: "Aperte play. O resto é com ele.",
        p: "O Tutio compara as fontes de todos os seus addons e começa pela melhor: a qualidade que você escolheu, com áudio e legenda no seu idioma. Se uma fonte falhar, ele passa para a próxima sem você perceber.",
      },
      {
        h: "Cada um com o seu perfil.",
        p: "Uma pessoa instala os addons uma vez, e todos os perfis e aparelhos da família recebem, com a opção de travar para ninguém bagunçar. Até oito perfis por casa, cada um com a sua biblioteca, o seu progresso e o que já assistiu.",
        img: "profiles",
        alt: "Tela Quem está assistindo, com cinco perfis, um deles infantil",
      },
      {
        h: "Leve no PC e no celular.",
        p: "Um app nativo pequeno, sem navegador embutido: abre rápido no PC e não pesa no celular. Com uma conta grátis, a sua biblioteca e o ponto de cada episódio vão junto para os seus outros aparelhos. Sem conta, tudo funciona igual e fica só neste aqui.",
        img: "rows",
        alt: "Fileiras com os filmes lançados no ano e o Top 10",
        phone: "O Tutio num celular Android, com a fileira Continuar assistindo",
      },
      {
        h: "Explore sem fim.",
        p: "Filmes e séries por popularidade, lançamentos e gênero, com capas grandes e páginas que carregam enquanto você rola.",
        img: "explore",
        alt: "Tela Explorar, com filtros de gênero e uma grade de capas",
      },
    ],
    detailsTitle: "Os detalhes que fazem diferença",
    details: [
      ["4K e HDR sem esforço", "O vídeo é decodificado pela placa de vídeo, então até 4K roda liso em computador simples."],
      ["Legendas no seu idioma", "Escolhidas sozinhas quando o áudio é em outra língua, com tamanho, cor e fundo do seu jeito."],
      ["Próximo episódio sozinho", "Acabou o episódio, o próximo começa. Dá para pular a contagem ou desligar."],
      ["Traga tudo do Nuvio e do Stremio", "Addons, biblioteca e progresso vêm em poucos toques: do Nuvio sem senha, do Stremio com o login dele, que não fica guardado."],
      ["Atualiza sozinho", "Versões novas chegam em segundo plano, e cada uma tem a assinatura conferida antes de instalar."],
      ["Em cinco idiomas", "Português, inglês, espanhol, francês e alemão, inclusive nos e-mails da conta."],
    ],
    privacyTitle: "Seus dados são seus.",
    privacy: [
      "Sem anúncios, sem rastreamento e sem venda de dados. Sem conta, o que você assiste fica só no seu aparelho; com ela, só viaja o que seus aparelhos precisam para ficar iguais.",
      'Quer sair? Excluir a conta em <a href="/conta">Minha conta</a> apaga tudo na hora. <a href="/privacidade">Leia a política de privacidade</a>.',
    ],
    travels: {
      h: "Com a conta, viajam",
      items: ["os perfis", "a biblioteca e as listas", "o progresso, as marcas de visto e o tempo assistido", "o idioma, o áudio e as legendas de cada perfil, e se ele pula aberturas e emenda episódios", "os endereços dos add‑ons", "o perfil principal e a trava dos add‑ons", "os PINs e os perfis infantis"],
    },
    stays: {
      h: "Nunca vão para a conta",
      items: ["as fontes dos vídeos", "suas buscas", "qualidade do vídeo, som e aparência", "o histórico das fontes"],
    },
    faqTitle: "Perguntas frequentes",
    faq: [
      ["O Tutio é de graça?", "Sim. É grátis, de código aberto (licença GPL-3.0) e sem anúncios nem assinatura."],
      [
        "O Tutio vem com filmes e séries?",
        "Não. O Tutio é um player: o conteúdo vem dos addons que você instala. Ele já vem com catálogos e legendas gratuitos (Cinemeta e OpenSubtitles). Você escolhe os outros addons e é responsável pelo que assiste.",
      ],
      [
        "Dá para usar sem instalar nada?",
        `Dá: abra <a href="${WEB_APP}">app.tutio.online</a> no Chrome, no Edge ou em outro navegador atual. É o mesmo Tutio, com perfis, biblioteca e a sua conta. O navegador toca links diretos nos formatos que ele entende; torrents e alguns formatos (HEVC, DTS) só tocam no app. Sem conta, os dados ficam naquele navegador e somem se você limpar os dados do site.`,
      ],
      ["Preciso criar conta?", "Não. A conta só serve para sincronizar entre aparelhos. Sem ela, o Tutio funciona completo."],
      [
        "Funciona com os addons do Stremio que eu já uso?",
        "Sim, o Tutio usa o mesmo formato de addon. Importe todos de uma vez da sua conta do Stremio ou do Nuvio, ou instale um por um colando o endereço do addon em Addons.",
      ],
      [
        "Posso escolher a fonte eu mesmo?",
        'Pode. Na página do título, toque em "Escolher a fonte eu mesmo". Para ver sempre a lista de fontes, agrupada por addon, mude Fontes para Manual em Ajustes.',
      ],
      [
        "Como coloco a família inteira?",
        'Crie uma conta grátis e os perfis da casa, até oito. Em cada aparelho, instale o Tutio e entre na mesma conta: perfis, addons e progresso chegam sozinhos. Para só o perfil principal mexer nos addons, ligue a trava dos addons em <a href="/conta">Minha conta</a>.',
      ],
      [
        "Como ponho um PIN ou um perfil infantil?",
        'Em <a href="/conta">Minha conta</a>, aqui no site, entrando com a sua conta do Tutio: cada perfil pode ter um PIN de 4 a 6 números, e qualquer um, menos o principal, pode virar infantil (só títulos para crianças). Os aparelhos recebem na próxima sincronização. Lá também se muda o idioma e as legendas de cada um, se vê o histórico e os aparelhos conectados, se troca o e-mail ou a senha e se exclui a conta. Sem conta não há PIN nem perfil infantil.',
      ],
      [
        "O Windows disse que o app é desconhecido. É seguro?",
        `É o aviso do SmartScreen para apps novos que ainda não têm certificado pago. Clique em "Mais informações" e depois em "Executar assim mesmo". O código é aberto e cada versão é compilada pelo GitHub, à vista de todos, em <a href="${GITHUB}/releases">${GITHUB_TEXT}/releases</a>.`,
      ],
      ["Tem para Mac, Linux, TV ou celular?", `O app é para Windows. No Mac, no Linux e no celular, use o <a href="${WEB_APP}">Tutio no navegador</a>, que também pode ser instalado. O app para Android está em pausa: continua disponível, mas sem novidades por enquanto. O app para Linux é o próximo; TV está nos planos.`],
      ["Esqueci a senha. E agora?", 'Na tela de entrar, toque em "Esqueceu a senha?". Chega um código no seu e-mail para criar uma nova.'],
      ["Como peço ajuda ou aviso de um erro?", `No app, em Ajustes › Ajuda e sobre, toque em "Relatar um problema por e-mail". Ou escreva para <a href="mailto:${CONTACT}">${CONTACT}</a>, ou abra uma issue no <a href="${GITHUB}/issues">GitHub</a>.`],
    ],
    closing: "Pronto para a próxima sessão?",
    footer: { help: "Ajuda", privacy: "Privacidade", terms: "Termos", contact: "Contato", source: "Código-fonte", tagline: "Feito no Brasil, com código aberto." },
    faqMore: 'Mais respostas, passo a passo, na <a href="/ajuda">página de ajuda</a>.',
    helpPath: "/ajuda",
    // The account page lives on app.tutio.online (ADR 0007); this path redirects there.
    accountPath: "/conta",
    privacyPath: "/privacidade",
    termsPath: "/termos",
  },
  en: {
    base: "/en/",
    other: { href: "/", label: "Português", lang: "pt-BR" },
    title: "Tutio: films and series from your add-ons, on Windows and in the browser",
    description:
      "Tutio brings films and series from your add-ons together in a light, good-looking app for Windows, or right in the browser, on computers and phones. It picks the best source on its own, has a profile for everyone at home and shows no ads. Free and open source.",
    nav: { features: "Features", start: "Get started", faq: "FAQ", download: "Download", account: "My account", web: "Open in the browser", open: "Open", menu: "Menu" },
    skip: "Skip to content",
    h1: ["Set it up once.", "Then just press Watch."],
    lead: "Tutio is a free, light app for watching films and series from your add-ons, the same ones Stremio uses. It picks the best source on its own, switches when one fails and brings your add-ons to every device in the family. Not a single ad.",
    download: "Download for Windows",
    android: "Download for Android",
    web: "Open in the browser",
    meta: `Free and <a href="${GITHUB}">open source</a>, for Windows 10 and 11 (64-bit). On a phone, use it in the browser.`,
    howToInstall: "How to install",
    version: "Version",
    demo: {
      label: "Sources found",
      pref: "You asked for 1080p with English audio",
      phases: [
        "Asks all your add-ons at once.",
        "Scores every source: whether it's the right episode, the quality, the language and how it has done on this device.",
        "Starts with the best. If it fails, moves to the next without asking and notes the failure.",
      ],
      sources: [
        ["1080p", "English audio", "Add-on B", "2.1 GB", 2],
        ["1080p", "English audio", "Add-on A", "2.4 GB", 4],
        ["4K", "Subtitled", "Add-on C", "14 GB", 0],
        ["720p", "English audio", "Add-on A", "900 MB", 1],
        ["1080p", "Cinema recording", "Add-on C", "1.6 GB", 3],
      ],
      trying: "Trying…",
      failed: "No answer",
      playing: "Playing",
      replay: "Play it again",
      note: "An illustration of automatic mode. Sources always come from the add-ons you installed.",
    },
    start: {
      title: "Up and running in three steps",
      steps: [
        {
          h: "Download, or open it in the browser",
          p: "No account needed. The language follows your device's and the first profile is ready.",
        },
        {
          h: "Bring your add-ons",
          p: 'Add-ons are services made by other people that tell Tutio what exists and where to play it from. Tutio has no films or series of its own: it comes with artwork and subtitles, but plays only once you add yours. Import the ones you use in Stremio or Nuvio, or paste an add-on\'s address. Don\'t have any? Add-ons, in the app, lists free ones, with public-domain films. <a href="/en/help#install-addon">See step by step</a>.',
        },
        {
          h: "Press Watch",
          p: "Automatic mode takes care of the source. Want the family along? Create a free account and sign in on each device: profiles, add-ons and progress arrive on their own.",
        },
      ],
      windows: { name: "Windows", req: "Windows 10 and 11, 64-bit", tip: 'If Windows warns about an unrecognised app, click "More info", then "Run anyway".' },
      androidCard: { name: "Android", req: "Android 7 or newer, on pause", tip: 'The app is on pause: you can download and use it, but it gets nothing new for now. It isn\'t on the Play Store. Open the downloaded file; if your phone blocks it, tap "Settings", turn on "Allow from this source" and go back.' },
      webCard: { name: "Browser", req: "Nothing to install, best in Chrome and Edge", tip: "For a phone, a Mac, Linux or a computer that isn't yours. It plays direct links in the formats the browser understands; torrents and formats like HEVC and DTS play only in the app." },
      next: "Linux is next. TVs are planned.",
    },
    shotAlt: "Tutio's home screen, with a featured film and the Continue watching row",
    features: [
      {
        h: "Press play. It handles the rest.",
        p: "Tutio compares the sources from all your add-ons and starts with the best one: the quality you chose, with audio and subtitles in your language. If a source fails, it moves to the next without you noticing.",
      },
      {
        h: "A profile for everyone.",
        p: "One person installs the add-ons once, and every profile and device in the family gets them, with a lock so nobody breaks the setup. Up to eight profiles per home, each with its own library, progress and seen marks.",
        img: "profiles",
        alt: "Who's watching screen with five profiles, one of them for kids",
      },
      {
        h: "Light on the PC and the phone.",
        p: "A small native app with no bundled browser: quick to open on the PC and easy on the phone. With a free account, your library and the spot in every episode follow you to your other devices. Without one, everything works the same and stays on this one.",
        img: "rows",
        alt: "Rows of this year's films and the top 10",
        phone: "Tutio on an Android phone, with the Continue watching row",
      },
      {
        h: "Explore without end.",
        p: "Films and series by popularity, new releases and genre, with big artwork and pages that keep loading as you scroll.",
        img: "explore",
        alt: "Explore screen with genre filters and a grid of posters",
      },
    ],
    detailsTitle: "The details that matter",
    details: [
      ["4K and HDR, effortlessly", "Video is decoded by the graphics card, so even 4K plays smoothly on a modest computer."],
      ["Subtitles in your language", "Picked for you when the audio is in another language, with size, colour and background your way."],
      ["Next episode, automatically", "When an episode ends, the next one starts. Skip the countdown or turn it off."],
      ["Bring everything from Nuvio and Stremio", "Add-ons, library and progress come over in a few taps: from Nuvio with no password, from Stremio with its sign-in, which isn't kept."],
      ["Updates itself", "New versions arrive in the background, and each one's signature is checked before it installs."],
      ["In five languages", "English, Portuguese, Spanish, French and German, account emails included."],
    ],
    privacyTitle: "Your data stays yours.",
    privacy: [
      "No ads, no tracking and no data sales. Without an account, what you watch stays on your device; with one, only what your devices need to match travels.",
      'Want out? Deleting the account in <a href="/en/account">My account</a> erases everything at once. <a href="/en/privacy">Read the privacy policy</a>.',
    ],
    travels: {
      h: "With an account, these travel",
      items: ["profiles", "the library and lists", "progress, seen marks and time watched", "each profile's language, audio and subtitles, and whether it skips intros and plays the next episode", "add‑on addresses", "the main profile and the add‑on lock", "PINs and kids profiles"],
    },
    stays: {
      h: "These never go to the account",
      items: ["video sources", "your searches", "video quality, sound and appearance", "the source history"],
    },
    faqTitle: "Questions",
    faq: [
      ["Is Tutio free?", "Yes. It's free, open source (GPL-3.0) and has no ads or subscription."],
      [
        "Does Tutio come with films and series?",
        "No. Tutio is a player: content comes from the add-ons you install. It ships with free catalogs and subtitles (Cinemeta and OpenSubtitles). You choose any other add-ons and are responsible for what you watch.",
      ],
      [
        "Can I use it without installing anything?",
        `Yes: open <a href="${WEB_APP}">app.tutio.online</a> in Chrome, Edge or another current browser. It's the same Tutio, with profiles, library and your account. A browser plays direct links in the formats it understands; torrents and some formats (HEVC, DTS) play only in the app. Without an account, your data stays in that browser and goes if you clear the site's data.`,
      ],
      ["Do I need an account?", "No. An account only syncs between devices. Without one, Tutio is complete."],
      [
        "Does it work with the Stremio add-ons I already use?",
        "Yes, Tutio uses the same add-on format. Import them all at once from your Stremio account or from Nuvio, or install them one by one by pasting the add-on's address in Add-ons.",
      ],
      [
        "Can I pick the source myself?",
        'Yes. On the title\'s page, tap "Pick a source myself". To always see the list of sources, grouped by add-on, set Sources to Manual in Settings.',
      ],
      [
        "How do I bring the whole family?",
        'Create a free account and the household\'s profiles, up to eight. On each device, install Tutio and sign in to the same account: profiles, add-ons and progress arrive on their own. To let only the main profile change the add-ons, turn on the add-on lock in <a href="/en/account">My account</a>.',
      ],
      [
        "How do I set a PIN or a kids profile?",
        'In <a href="/en/account">My account</a>, here on the website, signed in with your Tutio account: each profile can have a PIN of 4 to 6 digits, and any profile but the main one can be a kids profile (children\'s titles only). Devices get it on their next sync. That\'s also where you change each person\'s language and subtitles, see the history and the devices signed in, change the email or the password and delete the account. Without an account there\'s no PIN or kids profile.',
      ],
      [
        "Windows says the app is unrecognised. Is it safe?",
        `That's SmartScreen's notice for new apps without a paid certificate yet. Click "More info", then "Run anyway". The code is open and every version is built by GitHub in the open, at <a href="${GITHUB}/releases">${GITHUB_TEXT}/releases</a>.`,
      ],
      ["Is there a Mac, Linux, TV or phone version?", `The app is for Windows. On a Mac, Linux or a phone, use <a href="${WEB_APP}">Tutio in the browser</a>, which can be installed too. The Android app is on pause: still available, but with nothing new for now. A Linux app is next and TVs are planned.`],
      ["I forgot my password.", 'On the sign-in screen, choose "Forgot your password?". A code arrives by email to set a new one.'],
      ["How do I get help or report a bug?", `In the app, go to Settings › Help and about and tap "Report a problem by email". Or write to <a href="mailto:${CONTACT}">${CONTACT}</a>, or open an issue on <a href="${GITHUB}/issues">GitHub</a>.`],
    ],
    closing: "Ready for movie night?",
    footer: { help: "Help", privacy: "Privacy", terms: "Terms", contact: "Contact", source: "Source code", tagline: "Made in Brazil, in the open." },
    faqMore: 'More answers, step by step, on the <a href="/en/help">help page</a>.',
    helpPath: "/en/help",
    accountPath: "/en/account",
    privacyPath: "/en/privacy",
    termsPath: "/en/terms",
  },
};

const LEGAL = {
  "pt-BR": {
    privacy: {
      title: "Política de privacidade",
      body: `
<p>Esta política explica quais dados o Tutio usa, para quê e como você controla tudo. Ela vale para o app Tutio, para o Tutio no navegador (app.tutio.online), para a conta de sincronização e para o site tutio.online.</p>
<h2>Quem cuida dos seus dados</h2>
<p>O Tutio é um projeto de código aberto mantido por um desenvolvedor independente no Brasil, que é o controlador dos dados para fins da Lei Geral de Proteção de Dados (LGPD). Contato e encarregado: <a href="mailto:${CONTACT}">${CONTACT}</a>.</p>
<h2>Sem conta</h2>
<p>Sem conta, sua biblioteca, suas listas e seu histórico ficam no seu aparelho e não chegam até nós. O app conversa com os addons que você instalou, que recebem pedidos do seu aparelho, como qualquer site: o que você digita na busca, o código do título que você abre ou assiste e, para o calendário e o aviso de episódio novo, os códigos das séries que você acompanha. Ele também verifica se há atualizações em tutio.online e no GitHub e, para mostrar nomes, sinopses, capas, trailers, o elenco e a saga de um filme no seu idioma e pôr os títulos mais conhecidos primeiro na busca, pergunta ao TMDB (themoviedb.org), que recebe o código do título e o idioma, nunca o que você digita na busca, além do pedido do seu aparelho como qualquer site. Ao abrir a página de alguém do elenco ou da direção, o TMDB pode receber também o nome da pessoa. Os trailers tocam a partir do YouTube, que recebe o pedido como qualquer site. Em animes, para oferecer "Pular abertura", o Tutio pergunta ao AniSkip (aniskip.com) pelo código do anime no MyAnimeList e o número do episódio; quando o addon usa códigos do Kitsu, pergunta antes ao Kitsu (kitsu.app) qual é o código do MyAnimeList. Em filmes e séries, para isso e para avisar de uma cena depois dos créditos, o app pergunta ao IntroDB (introdb.app) pelo código do título no IMDb e os números da temporada e do episódio. Os três recebem só esses códigos, além do pedido do seu aparelho como qualquer site (dá para desligar em Ajustes, em "Buscar aberturas e créditos na internet").</p>
<p>As sugestões do Descobrir são calculadas no seu aparelho, a partir do que você assiste, guarda e diz ali que gosta ou que não interessa. O resultado dessa conta e as suas respostas ficam no aparelho (as respostas entram também nos backups que você fizer) e não vão para a sincronização. Para achar títulos parecidos, o app pede aos seus addons listas (por gênero, por exemplo) e as páginas dos títulos de que você mais gostou, e pede listas ao TMDB, que recebe os códigos de alguns títulos de que você gostou e alguns dos gêneros, décadas, idiomas e pessoas que mais combinam com você e, em "Para hoje", o gênero e a duração máxima que você escolher, além do pedido do seu aparelho como qualquer site. Tudo o que o app pergunta ao TMDB se desliga em Ajustes, em "Títulos e capas no seu idioma".</p>
<p>O Tutio guarda, para cada perfil, o tempo assistido: quanto tempo cada título ficou tocando em cada dia, em que parte do dia e se foi visto até o fim, com o nome, o ano, os gêneros e as pessoas principais dele. Ficam o ano atual e o anterior. Esse registro é da pessoa: fica no aparelho, entra nos backups que você fizer e, com conta, vai para ela como o resto; nós não o consultamos nem usamos. Em Ajustes, em "Histórico e privacidade", dá para desligar (nada mais é guardado) e apagar tudo; tirar um título do histórico, no app ou em Minha conta, apaga também o tempo dele, e limpar o histórico em Minha conta apaga todo ele.</p>
<p>Quando o app pergunta se há versão nova, o site conta quantas vezes isso acontece por dia, separando Windows e Android. Só esse número é guardado: nem o endereço IP, nem o aparelho, nem nada que diferencie uma pessoa da outra. Serve para sabermos quantas instalações estão em uso.</p>
<p>No Windows, se você ligar "Mostrar no Discord o que estou assistindo" em Ajustes (vem desligado, vale só para aquele computador e nunca para um perfil infantil), o Tutio conta ao aplicativo do Discord aberto no mesmo computador o nome do título, o episódio, o tempo assistido e o endereço da capa quando ela vem do TMDB ou do Metahub (o Discord busca a imagem lá), e o Discord mostra isso no seu perfil para quem vê a sua atividade lá. A conversa é local, entre os dois programas; o que o Discord faz com isso segue a política dele. Pausar, sair do player ou desligar a opção apaga o aviso.</p>
<p>Se você conectar um perfil ao Trakt ou ao SIMKL em Ajustes › Serviços conectados (nada é conectado sozinho, vale só para aquele perfil naquele aparelho e nunca para um perfil infantil), o Tutio manda ao serviço o que esse perfil assiste: o título, o episódio, quando você começou, pausou e parou (com a porcentagem) e o que você marcou como visto, e traz de lá o seu histórico e onde você parou. Só vão títulos identificados pelo IMDb ou pelo TMDB. A chave de acesso fica só no aparelho, fora da sincronização e dos backups. A conexão vai direto do aparelho ao serviço, sem passar por tutio.online. O que o Trakt e o SIMKL fazem com isso segue a política de cada um. Desconectar apaga a chave no aparelho e encerra a sessão no serviço; o que já foi enviado fica na sua conta do serviço. O Tutio usa o Trakt, mas não é endossado nem certificado pelo Trakt.</p>
<h2>Com conta</h2>
<p>Se você criar uma conta, guardamos:</p>
<ul>
<li>seu e-mail e sua senha (a senha é guardada de forma criptografada e ninguém consegue lê-la);</li>
<li>o que sincroniza: perfis (nome, cor, avatar, o PIN guardado só como hash e se é infantil), biblioteca, listas, progresso de cada vídeo, marcas de visto, tempo assistido, endereços dos addons, qual é o perfil principal, se a trava dos addons está ligada e o que cada perfil escolheu de idioma, áudio, legendas, próximo episódio e pular aberturas (qualidade, som, aparência e as outras preferências ficam só no aparelho);</li>
<li>os aparelhos conectados: para cada um, o programa e o sistema (por exemplo, "Tutio, Windows"), quando entrou, quando foi visto pela última vez e o endereço IP de então. Serve para você reconhecer e tirar um aparelho em Minha conta (que não mostra o IP) e para a segurança do login; some quando o aparelho sai da conta;</li>
<li>o idioma do app, para mandar os e-mails da conta no seu idioma;</li>
<li>o endereço IP de quem cria uma conta, para impedir cadastros em massa: ele deixa de valer depois de dois dias e é apagado no primeiro cadastro que alguém fizer depois disso.</li>
</ul>
<p>Nunca guardamos as fontes dos vídeos, buscas, arquivos nem o que você assiste além da sua biblioteca, do seu progresso e do tempo assistido.</p>
<h2>No navegador</h2>
<p>O Tutio no navegador (app.tutio.online) é o mesmo programa do app, rodando dentro da página. O que esta política diz sobre usar o Tutio com e sem conta vale ali também. O que muda é isto:</p>
<ul>
<li><b>O que fica guardado no navegador:</b> os perfis, a biblioteca, as listas, o progresso, o tempo assistido, o que você disse no Descobrir, os endereços dos addons, as preferências, as últimas buscas e, se você entrar, a sessão da conta. Tudo fica no armazenamento do próprio navegador, para o Tutio abrir do jeito que você deixou. Sem conta, nada disso chega até nós.</li>
<li><b>Por quanto tempo:</b> até você sair da conta ou limpar os dados do site no navegador (o próprio navegador pode apagar antes, se faltar espaço). Você continua conectado até sair. Ao sair, o Tutio apaga dali os perfis, a biblioteca, as listas, o progresso, o tempo assistido, o que você disse no Descobrir, os endereços dos addons e a sessão. O idioma, as últimas buscas e pequenos ajustes de tela (como a ordem da biblioteca) continuam no navegador: para apagar isso também, limpe os dados do site. Num computador que não é seu, faça as duas coisas.</li>
<li><b>Quem recebe pedidos do seu navegador:</b> os addons que você instalou, os servidores de onde vêm os vídeos, as capas e as legendas e, como no app, o TMDB, o YouTube, o AniSkip e o Kitsu. Cada um recebe o pedido como qualquer site, com o seu endereço IP. Os vídeos não passam por servidores do Tutio.</li>
<li><b>O que não existe ali:</b> o aviso no Discord, as conexões com o Trakt e o SIMKL e a contagem de atualizações.</li>
</ul>
<p>A página <b>Minha conta</b> (app.tutio.online/account) fala direto do seu navegador com o servidor da conta. A sessão dela é separada: fica só na aba aberta e some ao fechá-la; no navegador fica só o identificador dessa sessão, que não dá acesso a nada, para ela sair da lista de aparelhos na próxima vez que você entrar. O PIN é transformado em hash no navegador antes de sair dele.</p>
<p>Em app.tutio.online, o Tutio não usa cookies nem estatísticas de visita.</p>
<h2>Para que usamos</h2>
<p>Só para fazer a sincronização funcionar, proteger o serviço contra abuso e mandar e-mails da própria conta (código para confirmar o cadastro, código para entrar sem digitar a senha, código para criar nova senha, códigos para trocar o e-mail e aviso de senha alterada). Não há anúncios, venda de dados nem criação de perfil de consumo.</p>
<p>Bases legais (art. 7º da LGPD): execução do serviço que você pediu ao criar a conta (inciso V) e legítimo interesse na segurança do serviço (inciso IX), no caso do IP do cadastro e do dos aparelhos conectados.</p>
<h2>Com quem compartilhamos</h2>
<p>Usamos fornecedores que processam dados em nosso nome, sob contrato:</p>
<ul>
<li>Supabase: banco de dados e login da conta, em servidores nos Estados Unidos;</li>
<li>Resend: envio dos e-mails da conta;</li>
<li>Cloudflare: hospedagem do site tutio.online, com estatísticas de visita anônimas e sem cookies, e de app.tutio.online (o Tutio no navegador e a página Minha conta), sem estatísticas de visita;</li>
<li>GitHub: hospedagem dos instaladores e das atualizações.</li>
</ul>
<p>Como alguns desses servidores ficam fora do Brasil, há transferência internacional de dados, feita com as garantias contratuais desses fornecedores (art. 33 da LGPD).</p>
<h2>Por quanto tempo</h2>
<p>Enquanto a conta existir. Ao excluir a conta em Minha conta (tutio.online/conta), tudo o que estava guardado nela é apagado na hora. Cópias de segurança dos fornecedores podem manter dados por alguns dias antes de serem descartadas.</p>
<h2>Seus direitos</h2>
<p>Você pode, a qualquer momento: ver e corrigir seus dados no próprio app e em Minha conta (tutio.online/conta), levar seus dados com o backup em Ajustes, baixar ou limpar o histórico e excluir a conta em Minha conta e pedir informações sobre o tratamento. Para qualquer pedido, escreva para <a href="mailto:${CONTACT}">${CONTACT}</a>. Você também pode reclamar na Autoridade Nacional de Proteção de Dados (ANPD).</p>
<h2>Crianças</h2>
<p>A conta deve ser criada por um adulto. Perfis de crianças ficam dentro da conta de um adulto, que decide o que é instalado.</p>
<h2>Mudanças</h2>
<p>A data no alto desta página diz quando ela mudou pela última vez, e todas as versões anteriores estão no <a href="${GITHUB}/commits/main/site/build.mjs">histórico público do projeto</a>. O que uma versão nova do app faz de diferente com os seus dados está na <a href="${GITHUB}/blob/main/CHANGELOG.md">lista de novidades</a> dela.</p>
<p>Se um dia quisermos usar os dados da sua conta para outra finalidade ou compartilhá-los com mais alguém, avisaremos por e-mail antes de isso valer.</p>`,
    },
    terms: {
      title: "Termos de uso",
      body: `
<p>Ao usar o Tutio, você concorda com estes termos. Eles são curtos de propósito.</p>
<h2>O que o Tutio é</h2>
<p>O Tutio é um player que reúne, numa só tela, catálogos e vídeos fornecidos por addons de terceiros. O Tutio não hospeda, não fornece e não indexa filmes, séries ou qualquer outro conteúdo.</p>
<h2>Addons e conteúdo</h2>
<p>Você escolhe os addons que instala e é o único responsável pelo uso que faz deles e pelo conteúdo que acessa. Respeite os direitos autorais e as leis do seu país. O Tutio não tem relação com addons de terceiros nem controle sobre eles.</p>
<h2>Licença</h2>
<p>O Tutio é software livre, distribuído sob a licença GNU GPL versão 3 ou posterior. O código está em <a href="${GITHUB}">${GITHUB_TEXT}</a>. A marca e o logotipo do Tutio não fazem parte da licença do código.</p>
<h2>Conta</h2>
<ul>
<li>Use um e-mail seu e guarde bem a sua senha.</li>
<li>Uma conta por família: cada pessoa tem o seu perfil dentro dela.</li>
<li>Não use automação para criar contas nem tente sobrecarregar ou burlar o serviço.</li>
</ul>
<p>Contas usadas para abuso podem ser suspensas ou apagadas.</p>
<h2>O serviço</h2>
<p>O app e a sincronização são gratuitos e oferecidos como estão. Fazemos o possível para mantê-los no ar, mas não garantimos disponibilidade contínua. Se a sincronização for encerrada, avisaremos com antecedência, e seus dados continuam no seu computador.</p>
<h2>Responsabilidade</h2>
<p>Na medida permitida pela lei, o Tutio não se responsabiliza por danos causados pelo uso do app, por addons de terceiros ou pelo conteúdo acessado por meio deles. Nada aqui limita direitos que o Código de Defesa do Consumidor garante a você.</p>
<h2>Lei aplicável</h2>
<p>Estes termos seguem as leis do Brasil.</p>
<h2>Contato</h2>
<p><a href="mailto:${CONTACT}">${CONTACT}</a></p>`,
    },
  },
  en: {
    privacy: {
      title: "Privacy policy",
      body: `
<p>This policy explains which data Tutio uses, why, and how you control it. It covers the Tutio app, Tutio in the browser (app.tutio.online), the sync account and the tutio.online website.</p>
<h2>Who looks after your data</h2>
<p>Tutio is an open source project kept by an independent developer in Brazil, who is the data controller under Brazil's data protection law (LGPD). Contact and data protection officer: <a href="mailto:${CONTACT}">${CONTACT}</a>.</p>
<h2>Without an account</h2>
<p>Without an account, your library, lists and history stay on your device and never reach us. The app talks to the add-ons you installed, which receive requests from your device, like any website: what you type in search, the code of the title you open or watch and, for the calendar and the new episode mark, the codes of the series you follow. It also checks for updates at tutio.online and on GitHub and, to show names, synopses, posters, trailers, the cast and a movie's saga in your language and put the best-known titles first in search, asks TMDB (themoviedb.org), which gets the title's code and the language, never what you type in search, plus your device's request like any website. When you open the page of someone in the cast or a director, TMDB may also get the person's name. Trailers play from YouTube, which gets the request like any website. For anime, to offer "Skip intro", Tutio asks AniSkip (aniskip.com) using the anime's MyAnimeList code and the episode number; when the add-on uses Kitsu codes, it first asks Kitsu (kitsu.app) for the MyAnimeList code. For movies and series, for the same purpose and to tell you about a scene after the credits, the app asks IntroDB (introdb.app) using the title's IMDb code and the season and episode numbers. All three get only those codes, plus your device's request like any website (you can turn this off in Settings, under "Find intros and credits online").</p>
<p>Discover's suggestions are worked out on your device, from what you watch, save and say there that you like or aren't interested in. The result and your answers stay on the device (the answers also go into the backups you make) and don't sync. To find similar titles, the app asks your add-ons for lists (by genre, for example) and for the pages of the titles you liked most, and asks TMDB for lists, which gets the codes of a few titles you liked and some of the genres, decades, languages and people that fit you best and, in "Tonight", the genre and the maximum length you choose, plus your device's request like any website. Everything the app asks TMDB can be turned off in Settings, under "Titles and posters in your language".</p>
<p>Tutio keeps, for each profile, the time watched: how long each title played on each day, in which part of the day and whether it was watched to the end, with its name, year, genres and main people. The current year and the one before are kept. This record belongs to the person: it stays on the device, goes into the backups you make and, with an account, goes there like the rest; we neither look at it nor use it. In Settings, under "History and privacy", you can switch it off (nothing more is kept) and erase all of it; taking a title out of the history, in the app or in My account, erases the time spent on it too, and clearing the history in My account erases all of it.</p>
<p>When the app asks whether there's a new version, the site counts how many times that happens each day, Windows and Android apart. Only that number is kept: no IP address, no device, nothing that tells one person from another. It tells us how many installs are in use.</p>
<p>On Windows, if you turn on "Show what I'm watching on Discord" in Settings (off by default, for that computer only and never for a kids profile), Tutio tells the Discord app running on the same computer the title's name, the episode, the time watched and the poster's address when it comes from TMDB or Metahub (Discord fetches the image from there), and Discord shows it on your profile to whoever can see your activity there. That talk stays local, between the two programs; what Discord does with it follows its own policy. Pausing, leaving the player or turning the option off clears it.</p>
<p>If you connect a profile to Trakt or SIMKL in Settings › Connected services (nothing connects by itself, it holds only for that profile on that device and never for a kids profile), Tutio sends the service what that profile watches: the title, the episode, when you started, paused and stopped (with the percentage) and what you marked as seen, and brings back your history and where you stopped there. Only titles identified by IMDb or TMDB go. The access key stays on the device, out of sync and backups. The connection goes straight from the device to the service, never through tutio.online. What Trakt and SIMKL do with it follows each one's policy. Disconnecting deletes the key on the device and ends the session on the service; what was already sent stays in your account there. Tutio uses Trakt but is not endorsed or certified by Trakt.</p>
<h2>With an account</h2>
<p>If you create an account, we keep:</p>
<ul>
<li>your email and password (the password is stored encrypted and nobody can read it);</li>
<li>what syncs: profiles (name, colour, avatar, the PIN kept only as a hash and whether it's a kids profile), library, lists, progress in each video, seen marks, time watched, add-on addresses, which profile is the main one, whether the add-on lock is on and what each profile chose for language, audio, subtitles, the next episode and skipping intros (quality, sound, appearance and the other preferences stay on the device);</li>
<li>the devices signed in: for each one, the program and the system (for example, "Tutio, Windows"), when it signed in, when it was last seen and the IP address it had then. It lets you recognise a device and sign it out in My account (which doesn't show the IP) and keeps sign-in secure; it goes when the device signs out;</li>
<li>the app language, so account emails arrive in it;</li>
<li>the IP address of whoever creates an account, to stop mass sign-ups: it stops counting after two days and is erased at the first sign-up anyone makes after that.</li>
</ul>
<p>We never keep video sources, searches, files or anything you watch beyond your library, progress and time watched.</p>
<h2>In the browser</h2>
<p>Tutio in the browser (app.tutio.online) is the same program as the app, running inside the page. What this policy says about using Tutio with and without an account holds there too. This is what changes:</p>
<ul>
<li><b>What is kept in the browser:</b> profiles, the library, lists, progress, time watched, what you said on Discover, add-on addresses, preferences, your latest searches and, if you sign in, the account's session. All of it stays in the browser's own storage, so Tutio opens the way you left it. Without an account, none of it reaches us.</li>
<li><b>For how long:</b> until you sign out or clear the site's data in the browser (the browser itself may erase it earlier if it runs out of space). You stay signed in until you sign out. Signing out erases the profiles, the library, lists, progress, time watched, what you said on Discover, add-on addresses and the session from there. The language, your latest searches and small screen choices (such as the library's order) stay in the browser: to erase those too, clear the site's data. On a computer that isn't yours, do both.</li>
<li><b>Who gets requests from your browser:</b> the add-ons you installed, the servers the videos, posters and subtitles come from and, as in the app, TMDB, YouTube, AniSkip and Kitsu. Each gets the request like any website, with your IP address. Videos don't pass through Tutio's servers.</li>
<li><b>What doesn't exist there:</b> the Discord notice, the Trakt and SIMKL connections and the count of update checks.</li>
</ul>
<p>The <b>My account</b> page (app.tutio.online/account) talks straight from your browser to the account's server. Its session is separate: it stays only in the open tab and goes when you close it; the browser keeps only that session's identifier, which gives no access to anything, so that it leaves the list of devices the next time you sign in. A PIN is turned into a hash in the browser before it leaves.</p>
<p>On app.tutio.online, Tutio uses no cookies or visit statistics.</p>
<h2>What we use it for</h2>
<p>Only to make sync work, to protect the service from abuse and to send the account's own emails (a code to confirm the sign-up, a code to sign in without typing the password, a code to set a new password, codes to change the email and a notice when the password changes). There are no ads, no data sales and no profiling.</p>
<h2>Who we share it with</h2>
<p>We use providers that process data on our behalf, under contract:</p>
<ul>
<li>Supabase: account database and sign-in, on servers in the United States;</li>
<li>Resend: sending account emails;</li>
<li>Cloudflare: hosting tutio.online, with anonymous, cookie-free visit statistics, and app.tutio.online (Tutio in the browser and the My account page), with no visit statistics;</li>
<li>GitHub: hosting installers and updates.</li>
</ul>
<h2>How long</h2>
<p>For as long as the account exists. Deleting the account in My account (tutio.online/account) erases everything stored for it at once. Providers' backups may keep data for a few days before it's discarded.</p>
<h2>Your rights</h2>
<p>At any time you can see and correct your data in the app and in My account (tutio.online/account), take it with you through the backup in Settings, download or clear the history and delete the account in My account, and ask how it's handled. For any request, write to <a href="mailto:${CONTACT}">${CONTACT}</a>.</p>
<h2>Children</h2>
<p>Accounts must be created by an adult. Children's profiles live inside an adult's account, who decides what gets installed.</p>
<h2>Changes</h2>
<p>The date at the top of this page says when it last changed, and every earlier version is in the <a href="${GITHUB}/commits/main/site/build.mjs">project's public history</a>. What a new version of the app does differently with your data is in its <a href="${GITHUB}/blob/main/CHANGELOG.md">list of what's new</a>.</p>
<p>If we ever want to use your account's data for another purpose or share it with someone else, we'll email you before that applies.</p>`,
    },
    terms: {
      title: "Terms of use",
      body: `
<p>By using Tutio you agree to these terms. They're short on purpose.</p>
<h2>What Tutio is</h2>
<p>Tutio is a player that brings together, on one screen, catalogs and videos provided by third-party add-ons. Tutio doesn't host, provide or index films, series or any other content.</p>
<h2>Add-ons and content</h2>
<p>You choose the add-ons you install and are solely responsible for how you use them and for the content you access. Respect copyright and the laws of your country. Tutio has no relationship with, or control over, third-party add-ons.</p>
<h2>Licence</h2>
<p>Tutio is free software, released under the GNU GPL version 3 or later. The code is at <a href="${GITHUB}">${GITHUB_TEXT}</a>. The Tutio name and logo are not part of the code licence.</p>
<h2>Account</h2>
<ul>
<li>Use your own email and keep your password safe.</li>
<li>One account per household: everyone gets a profile inside it.</li>
<li>Don't use automation to create accounts or try to overload or get around the service.</li>
</ul>
<p>Accounts used for abuse may be suspended or deleted.</p>
<h2>The service</h2>
<p>The app and sync are free and provided as is. We do our best to keep them running but don't guarantee continuous availability. If sync is ever shut down, we'll give notice in advance, and your data stays on your computer.</p>
<h2>Liability</h2>
<p>To the extent the law allows, Tutio isn't liable for damage caused by using the app, by third-party add-ons or by content reached through them. Nothing here limits rights consumer law gives you.</p>
<h2>Governing law</h2>
<p>These terms follow the laws of Brazil.</p>
<h2>Contact</h2>
<p><a href="mailto:${CONTACT}">${CONTACT}</a></p>`,
    },
  },
};

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const DL_ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4v11m0 0-4.5-4.5M12 15l4.5-4.5M5 19h14"/></svg>';

function page(lang, { path, title, description, body, alternate, jsonLd }) {
  const t = L[lang];
  // Portuguese of any country gets the Brazilian pages; whoever speaks neither gets English, as
  // on the account page (R-SYNC-13).
  const [pt, en] = lang === "en" ? [alternate, path] : [path, alternate];
  const alt = alternate
    ? [["pt-BR", pt], ["pt", pt], ["en", en], ["x-default", en]].map(([code, to]) => `<link rel="alternate" hreflang="${code}" href="${SITE}${to}">`).join("\n")
    : "";
  // The same links twice: in the bar where they fit, in the menu where they don't (style.css).
  const links = (cls = "") =>
    [
      [`${t.base}#recursos`, t.nav.features],
      [`${t.base}#comecar`, t.nav.start],
      [`${t.base}#perguntas`, t.nav.faq],
      [t.accountPath, t.nav.account],
    ]
      .map(([href, label]) => `      <a ${cls}href="${href}">${label}</a>`)
      .concat(`      <a ${cls}href="${WEB_APP}" data-web-link>${t.nav.web}</a>`)
      .concat(`      <a ${cls}href="${alternate ?? t.other.href}" hreflang="${t.other.lang}" lang="${t.other.lang}">${t.other.label}</a>`)
      .join("\n");
  return `<!DOCTYPE html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<meta name="description" content="${esc(description)}">
<link rel="canonical" href="${SITE}${path}">
${alt}
<meta name="theme-color" content="#0d1019">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Tutio">
<meta property="og:locale" content="${lang === "en" ? "en_US" : "pt_BR"}">
<meta property="og:title" content="${esc(title)}">
<meta property="og:description" content="${esc(description)}">
<meta property="og:url" content="${SITE}${path}">
<meta property="og:image" content="${SITE}/img/og-${PICTURES[lang]}.jpg">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="/favicon.png" type="image/png">
<link rel="preload" href="/fonts/outfit-latin-wght-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/style.css">
${jsonLd ?? ""}
</head>
<body>
<a class="skip" href="#main">${t.skip}</a>
<header class="top">
  <div class="wrap">
    <a class="brand" href="${t.base}"><img src="/img/mark-dark.png" alt="" width="30" height="30">Tutio</a>
    <nav aria-label="${lang === "en" ? "Main" : "Principal"}">
${links('class="section-link" ')}
      <a class="btn small primary" href="/download" data-dl data-web="${WEB_APP}" data-web-label="${t.nav.open}">${t.nav.download}</a>
      <details class="menu">
        <summary aria-label="${t.nav.menu}"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M4 8h16M4 16h16"/></svg></summary>
        <div>
${links()}
        </div>
      </details>
    </nav>
  </div>
</header>
<main id="main">
${body}
</main>
<footer>
  <div class="wrap">
    <span>© 2026 Tutio. ${t.footer.tagline}</span>
    <nav aria-label="${lang === "en" ? "Footer" : "Rodapé"}">
      <a href="${t.helpPath}">${t.footer.help}</a>
      <a href="${t.accountPath}">${t.nav.account}</a>
      <a href="${WEB_APP}">${t.nav.web}</a>
      <a href="${t.privacyPath}">${t.footer.privacy}</a>
      <a href="${t.termsPath}">${t.footer.terms}</a>
      <a href="mailto:${CONTACT}">${t.footer.contact}</a>
      <a href="${GITHUB}">${t.footer.source}</a>
      <a href="${alternate ?? t.other.href}" hreflang="${t.other.lang}" lang="${t.other.lang}">${t.other.label}</a>
    </nav>
  </div>
</footer>
<script>${INLINE_SCRIPT}</script>
<!-- Cloudflare Web Analytics: anonymous, no cookies (see the privacy policy). -->
<script defer src="https://static.cloudflareinsights.com/beacon.min.js" data-cf-beacon='{"token": "9176d767cda34a4db2a540999a5921ae"}'></script>
</body>
</html>
`;
}

/** The language of the app's pictures (site/shots.mjs) on each language's pages, as in their names. */
const PICTURES = { "pt-BR": "pt", en: "en" };

/** A screenshot in the light of its own picture; `phone` adds the phone layout over its corner. */
function shot(lang, picture, alt, eager = false, phone = null) {
  const name = `${picture}-${PICTURES[lang]}`;
  const lazy = ' loading="lazy" decoding="async"';
  return `<figure class="shot${phone ? " with-phone" : ""}" style="--glow:url(/img/${name}-800.webp)">
  <img src="/img/${name}.webp" srcset="/img/${name}-800.webp 800w, /img/${name}.webp 1600w" sizes="(max-width: 860px) 100vw, 1240px" width="1600" height="1000" alt="${esc(alt)}"${eager ? ' fetchpriority="high"' : lazy}>${
    phone ? `
  <img class="phone" src="/img/phone-home-${PICTURES[lang]}.webp" width="780" height="1688" alt="${esc(phone)}"${lazy}>` : ""
  }
</figure>`;
}

const PLAY_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M8 5.5v13a1 1 0 0 0 1.5.86l10.6-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5Z"/></svg>';
const REPLAY_ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 12a8 8 0 1 0 2.4-5.7M4 4v4.5h4.5"/></svg>';

/** The automatic mode, acted out: add-ons answer, the sources are scored, the best fails, the next plays.
 *  The markup is the end state; the page's script rewinds it and plays it once in view. */
function autopick(lang, t) {
  const d = t.demo;
  const f = t.features[0];
  // How the demo ends: the best source failed, the second one plays, the rest were never tried.
  const endState = ["failed", "playing"];
  const rows = d.sources
    .map(([q, what, addon, size, arrive], slot) => {
      const state = endState[slot] ?? "";
      return `      <li class="src${slot === d.sources.length - 1 ? " cam" : ""}" data-slot="${slot}" data-arrive="${arrive}" data-state="${state}" style="--slot:${slot}">
        <span class="q">${q}</span>
        <span class="what"><b>${what}</b><small><span>${addon}</span><span>${size}</span></small></span>
        <span class="status"><span class="s-trying"><i></i>${d.trying}</span><span class="s-failed">${d.failed}</span><span class="s-playing">${PLAY_ICON}${d.playing}</span></span>
      </li>`;
    })
    .join("\n");
  return `<section id="assistir" class="wrap autopick">
  <div class="copy">
    <h2>${f.h}</h2>
    <p>${f.p}</p>
    <ol class="phases">
${d.phases.map((p) => `      <li>${p}</li>`).join("\n")}
    </ol>
    <button class="btn small replay" type="button" hidden>${REPLAY_ICON}${d.replay}</button>
  </div>
  <figure class="demo-fig">
    <div class="demo ranked lit" aria-hidden="true" style="--glow:url(/img/home-${PICTURES[lang]}-800.webp)">
      <div class="demo-head"><b>${d.label}</b><span data-count>${d.sources.length}</span></div>
      <p class="demo-pref">${d.pref}</p>
      <ol class="srcs" style="--rows:${d.sources.length}">
${rows}
      </ol>
    </div>
    <figcaption>${d.note}</figcaption>
  </figure>
</section>`;
}

const PC_ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/></svg>';
const PHONE_ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="6.5" y="2.5" width="11" height="19" rx="2.5"/><path d="M11 18.5h2"/></svg>';

const BROWSER_ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M3 9h18M6.5 6.5h.01M9.5 6.5h.01"/></svg>';

/** Getting started is a real sequence, so it is numbered; the first step carries the downloads. */
function start(t) {
  const s = t.start;
  const BUTTON = { win: "primary dl-win", droid: "dl-droid", web: "dl-web" };
  const platform = (p, href, icon, label, cls) => `<div class="platform ${cls}">
          <div class="pname">${icon}<span><b>${p.name}</b><small>${p.req}</small></span></div>
          <a class="btn ${BUTTON[cls]}" href="${href}">${cls === "web" ? "" : DL_ICON}${label}</a>
          <p>${p.tip}</p>
        </div>`;
  const downloads = `<div class="platforms">
        ${platform(s.windows, "/download", PC_ICON, t.download, "win")}
        ${platform(s.webCard, WEB_APP, BROWSER_ICON, t.web, "web")}
        ${platform(s.androidCard, "/download/android", PHONE_ICON, t.android, "droid")}
      </div>`;
  return `<section id="comecar" class="wrap start">
  <h2 class="section-title">${s.title}</h2>
  <ol class="steps">
${s.steps
  .map(
    (st, i) => `    <li>
      <h3><span class="n" aria-hidden="true">${i + 1}</span>${st.h}</h3>
      <div class="body"><p>${st.p}</p>${i === 0 ? downloads : ""}</div>
    </li>`,
  )
  .join("\n")}
  </ol>
  <p class="next">${s.next}</p>
</section>`;
}

function home(lang) {
  const t = L[lang];
  const cta = `<div class="cta">
      <a class="btn primary dl-win" href="/download">${DL_ICON}${t.download}</a>
      <a class="btn dl-web" href="${WEB_APP}">${t.web}</a>
      <a class="btn dl-droid" href="/download/android">${DL_ICON}${t.android}</a>
    </div>`;
  const jsonLd = `<script type="application/ld+json">${JSON.stringify({
    "@context": "https://schema.org",
    "@type": "SoftwareApplication",
    name: "Tutio",
    url: SITE + t.base,
    description: t.description,
    inLanguage: lang,
    applicationCategory: "MultimediaApplication",
    operatingSystem: "Windows 10, Windows 11, Android 7+, any with a current web browser",
    downloadUrl: `${SITE}/download`,
    screenshot: `${SITE}/img/home-${PICTURES[lang]}.webp`,
    license: "https://www.gnu.org/licenses/gpl-3.0.html",
    isAccessibleForFree: true,
    offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
  }).replace(/</g, "\\u003c")}</script>`;
  const body = `
<section class="hero">
  <div class="wrap">
    <h1>${t.h1.map((l) => `<span>${l}</span>`).join(" ")}</h1>
    <p class="lead">${t.lead}</p>
    ${cta}
    <p class="meta">${t.meta} <a href="#comecar">${t.howToInstall}</a>. <span data-version="${t.version}"></span></p>
    ${shot(lang, "home", t.shotAlt, true)}
  </div>
</section>
${autopick(lang, t)}
<section id="recursos" class="wrap features" aria-label="${t.nav.features}">
${t.features
  .slice(1)
  .map(
    (f) => `  <article class="feature">
    <div class="copy"><h2>${f.h}</h2><p>${f.p}</p></div>
    ${shot(lang, f.img, f.alt, false, f.phone)}
  </article>`,
  )
  .join("\n")}
</section>
<section class="wrap details">
  <h2 class="section-title">${t.detailsTitle}</h2>
  <ul>
${t.details.map(([b, s]) => `    <li><b>${b}</b><span>${s}</span></li>`).join("\n")}
  </ul>
</section>
${start(t)}
<section class="wrap privacy">
  <h2 class="section-title">${t.privacyTitle}</h2>
  <div>
    <p>${t.privacy[0]}</p>
    <div class="ledger">
${[t.travels, t.stays].map((g) => `      <div><h3>${g.h}</h3><ul>${g.items.map((i) => `<li>${i}</li>`).join("")}</ul></div>`).join("\n")}
    </div>
    <p>${t.privacy[1]}</p>
  </div>
</section>
<section id="perguntas" class="wrap faq">
  <h2 class="section-title">${t.faqTitle}</h2>
  <div>
${t.faq.map(([q, a]) => `    <details><summary>${q}</summary><div class="answer"><p>${a}</p></div></details>`).join("\n")}
    <p class="faq-more">${t.faqMore}</p>
  </div>
</section>
<section class="closing">
  <div class="wrap">
    <h2>${t.closing}</h2>
    ${cta}
  </div>
</section>`;
  return page(lang, { path: t.base, title: t.title, description: t.description, body, alternate: t.other.href, jsonLd });
}

function legal(lang, kind) {
  const t = L[lang];
  const doc = LEGAL[lang][kind];
  const path = kind === "privacy" ? t.privacyPath : t.termsPath;
  const other = L[t.other.lang];
  const alternate = kind === "privacy" ? other.privacyPath : other.termsPath;
  const updated = lang === "en" ? `Last updated ${UPDATED[kind].en}.` : `Atualizada em ${UPDATED[kind]["pt-BR"]}.`;
  const body = `<article class="legal"><div class="wrap"><h1>${doc.title}</h1><p class="updated">${updated}</p>${doc.body}</div></article>`;
  return page(lang, { path, title: `${doc.title} | Tutio`, description: doc.title, body, alternate });
}

/** The help page: a table of contents beside the article, each section linkable. */
function help(lang) {
  const t = L[lang];
  const h = HELP[lang];
  const other = L[t.other.lang];
  const fill = (s) => s.replaceAll("{contact}", CONTACT).replaceAll("{github}", GITHUB).replaceAll("{webapp}", WEB_APP);
  const body = `<article class="help">
  <div class="wrap">
    <div class="help-head">
      <h1>${h.title}</h1>
      <p>${h.lead}</p>
    </div>
    <div class="help-grid">
      <nav class="toc" aria-labelledby="toc-title">
        <h2 id="toc-title">${h.toc}</h2>
        <ol>
${h.sections.map((s) => `          <li><a href="#${s.id}">${s.h}</a></li>`).join("\n")}
        </ol>
      </nav>
      <div class="help-body">
${h.sections.map((s) => `        <section id="${s.id}"><h2>${s.h}</h2>${fill(s.body)}\n        </section>`).join("\n")}
        <p class="help-more">${fill(h.more)}</p>
      </div>
    </div>
  </div>
</article>`;
  return page(lang, { path: t.helpPath, title: `${h.title} | Tutio`, description: h.description, body, alternate: other.helpPath });
}

function write(rel, html) {
  const file = join(dist, rel);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, html);
}

rmSync(dist, { recursive: true, force: true });
cpSync(join(root, "public"), dist, { recursive: true });
// The page's one inline script is allowed by its hash, not by 'unsafe-inline'.
const headers = join(dist, "_headers");
const csp = readFileSync(headers, "utf8");
if (!csp.includes("script-src 'self' 'unsafe-inline'")) throw new Error("_headers: script-src changed, update build.mjs");
writeFileSync(headers, csp.replace("script-src 'self' 'unsafe-inline'", `script-src 'self' '${SCRIPT_HASH}'`));
writeFileSync(join(dist, "style.css"), readFileSync(join(root, "src/style.css")));
write("index.html", home("pt-BR"));
write("en/index.html", home("en"));
write("privacidade.html", legal("pt-BR", "privacy"));
write("termos.html", legal("pt-BR", "terms"));
write("en/privacy.html", legal("en", "privacy"));
write("en/terms.html", legal("en", "terms"));
write("ajuda.html", help("pt-BR"));
write("en/help.html", help("en"));
write(
  "404.html",
  page("pt-BR", {
    path: "/404",
    title: "Página não encontrada | Tutio",
    description: "Página não encontrada",
    body: `<article class="legal lost"><div class="wrap"><h1>Esta página não existe.</h1><p class="updated">O endereço pode ter mudado. <a href="/">Voltar para o início</a> ou <a href="/download" data-dl data-web="${WEB_APP}" data-web-label="abrir o Tutio no navegador">baixar o Tutio</a>.</p><p class="updated" lang="en">This page doesn't exist. <a href="/en/">Go to the home page</a> or <a href="/download" data-dl data-web="${WEB_APP}" data-web-label="open Tutio in the browser">download Tutio</a>.</p></div></article>`,
  }),
);
write(
  "sitemap.xml",
  `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${["/", "/en/", "/ajuda", "/en/help", "/privacidade", "/termos", "/en/privacy", "/en/terms"].map((p) => `  <url><loc>${SITE}${p}</loc></url>`).join("\n")}
</urlset>
`,
);
// A plain-text summary for answer engines and language models (llmstxt.org), in English with
// links to both languages. It names no add-on that brings videos (ADR 0001).
write(
  "llms.txt",
  `# Tutio

> Tutio is a free, open-source (GPL-3.0) media center for Windows and the browser that works
> with Stremio add-ons. It picks the best source on its own, switches when one fails, keeps a
> profile for everyone at home and shows no ads.

- Platforms: Windows 10 and 11 (64-bit), and any current browser, on computers and phones. The
  Android app (Android 7 or newer) is on pause: still available, with nothing new for now. Linux is
  next; TVs are planned.
- In the browser: ${WEB_APP} runs the same program with nothing to install. It plays direct
  links in the formats the browser understands; torrents and some formats (HEVC, DTS) need the app.
- Content: Tutio hosts, provides and indexes no films or series. Everything comes from the
  add-ons each person installs; it ships only with free catalogs and subtitles (Cinemeta and
  OpenSubtitles). People choose their other add-ons and are responsible for what they watch.
- Account: optional and free, only to sync profiles, library, lists, progress, time watched,
  each profile's language and subtitle choices and add-on addresses between a household's devices. Without one, the app is complete on its device.
- Account page: ${SITE}/account (pt-BR: ${SITE}/conta) changes the password, a profile's PIN,
  kids profiles and the family add-on lock, and deletes the account.
- Privacy: no ads, no tracking, no data sales. Video sources, searches and the device's own
  settings (video quality, sound, appearance) never go to the account.
- Languages: English, Portuguese, Spanish, French and German.

## Pages

- [Home (English)](${SITE}/en/): what Tutio does, downloads, FAQ
- [Início (português)](${SITE}/): a mesma página em português
- [Help](${SITE}/en/help): step by step, from installing to sync
- [Privacy policy](${SITE}/en/privacy)
- [Terms of use](${SITE}/en/terms)
- [Source code](${GITHUB})
- [Tutio in the browser](${WEB_APP})
- [Download for Windows](${SITE}/download) and [for Android](${SITE}/download/android)
`,
);
write("robots.txt", `User-agent: *\nAllow: /\nSitemap: ${SITE}/sitemap.xml\n# A plain-text summary: ${SITE}/llms.txt\n`);
console.log("site/dist ready");
