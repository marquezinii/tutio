// Builds tutio.online into site/dist: Portuguese at /, English at /en/.
// Run: node site/build.mjs   (deploy: pnpm wrangler deploy, the pinned wrangler run in site/)
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const dist = join(root, "dist");

// Header gets its hairline once the page scrolls; the version comes from the live update feed.
const INLINE_SCRIPT = `
  const bar = document.querySelector(".top");
  addEventListener("scroll", () => bar.classList.toggle("scrolled", scrollY > 8), { passive: true });
  const v = document.querySelector("[data-version]");
  if (v) fetch("/latest.json?site").then((r) => r.json()).then((j) => { v.textContent = v.dataset.version + " " + j.version; }).catch(() => {});
`;
const SCRIPT_HASH = `sha256-${createHash("sha256").update(INLINE_SCRIPT).digest("base64")}`;
const SITE = "https://tutio.online";
const GITHUB = "https://github.com/marquezinii/tutio";
const CONTACT = "contact@tutio.online";
const UPDATED = { "pt-BR": "19 de dezembro de 2026", en: "December 19, 2026" };

const L = {
  "pt-BR": {
    base: "/",
    other: { href: "/en/", label: "English", lang: "en" },
    title: "Tutio: filmes e séries dos seus add-ons, num app leve para Windows e Android",
    description:
      "O Tutio junta filmes e séries dos seus add-ons num app leve e bonito para Windows e Android. Escolhe a melhor fonte sozinho, tem um perfil para cada pessoa e não tem anúncios. Grátis e de código aberto.",
    nav: { features: "Recursos", faq: "Perguntas", download: "Baixar" },
    h1: "Configure uma vez. Depois é só apertar Assistir.",
    lead: "O Tutio é um media center grátis e leve para Windows e celulares Android, compatível com os add-ons do Stremio. Ele escolhe a melhor fonte sozinho, troca quando uma falha e leva os seus add-ons para os aparelhos da família inteira. Sem um anúncio sequer.",
    download: "Baixar para Windows",
    android: "Baixar para Android",
    github: "Ver o código",
    meta: "Grátis e de código aberto, para Windows 10 e 11 (64 bits) e Android 7 ou mais novo. No Windows, se aparecer o aviso de app desconhecido, clique em \"Mais informações\" e em \"Executar assim mesmo\". No Android, permita a instalação quando o celular pedir: o app não está na Play Store.",
    version: "Versão",
    shotAlt: "Tela inicial do Tutio, com um filme em destaque e a fileira Continuar assistindo",
    features: [
      {
        h: "Aperte play. O resto é com ele.",
        p: "O Tutio compara as fontes de todos os seus add-ons e começa pela melhor: a qualidade que você escolheu, com áudio e legenda no seu idioma. Se uma fonte falhar, ele passa para a próxima sem você perceber.",
        img: "home",
        alt: "Filme em destaque na tela inicial, com os botões Assistir e Biblioteca",
      },
      {
        h: "Cada um com o seu perfil.",
        p: "Uma pessoa instala os add-ons uma vez, e todos os perfis e aparelhos da família recebem, com a opção de travar para ninguém bagunçar. Até oito perfis por casa, cada um com a sua biblioteca, o seu progresso e o que já assistiu.",
        img: "profiles",
        alt: "Tela Quem está assistindo, com quatro perfis",
      },
      {
        h: "Leve no PC e no celular.",
        p: "Um app nativo pequeno, sem navegador embutido: abre rápido no PC e não pesa no celular. Com uma conta grátis, a sua biblioteca e o ponto de cada episódio vão junto para os seus outros aparelhos. Sem conta, tudo funciona igual e fica só neste aqui.",
        img: "rows",
        alt: "Fileiras de filmes lançados no ano e filmes populares",
      },
      {
        h: "Explore sem fim.",
        p: "Filmes e séries por popularidade, lançamentos e gênero, com capas grandes e páginas que carregam enquanto você rola.",
        img: "explore",
        alt: "Tela Explorar com filtros de gênero e uma grade de capas",
      },
    ],
    detailsTitle: "Os detalhes que fazem diferença",
    details: [
      ["4K e HDR sem esforço", "O vídeo é decodificado pela placa de vídeo, então até 4K roda liso em computador simples."],
      ["Legendas no seu idioma", "Escolhidas sozinhas quando o áudio é em outra língua, com tamanho, cor e fundo do seu jeito."],
      ["Próximo episódio sozinho", "Acabou o episódio, o próximo começa. Dá para pular a contagem ou desligar."],
      ["Traga tudo do Nuvio e do Stremio", "Add-ons, biblioteca e progresso vêm em poucos toques: do Nuvio sem senha, do Stremio com o login dele, que não fica guardado."],
      ["Atualiza sozinho", "Versões novas chegam em segundo plano, e cada uma tem a assinatura conferida antes de instalar."],
      ["Em cinco idiomas", "Português, inglês, espanhol, francês e alemão, inclusive nos e-mails da conta."],
    ],
    privacyTitle: "Seus dados são seus.",
    privacy: [
      "Sem anúncios, sem rastreamento e sem venda de dados. O Tutio não sabe o que você assiste.",
      "A conta é opcional. Com ela, viajam só os perfis, a biblioteca, o progresso, as marcas de visto, os endereços dos add-ons e quem é o perfil principal. As fontes dos vídeos nunca saem do seu aparelho.",
      'Quer sair? Apagar a conta em Configurações apaga tudo na hora. <a href="/privacidade">Leia a política de privacidade</a>.',
    ],
    faqTitle: "Perguntas frequentes",
    faq: [
      ["O Tutio é de graça?", "Sim. É grátis, de código aberto (licença GPL-3.0) e sem anúncios nem assinatura."],
      [
        "O Tutio vem com filmes e séries?",
        "Não. O Tutio é um player: o conteúdo vem dos add-ons que você instala. Ele já vem com catálogos e legendas gratuitos (Cinemeta e OpenSubtitles). Você escolhe os outros add-ons e é responsável pelo que assiste.",
      ],
      ["Preciso criar conta?", "Não. A conta só serve para sincronizar entre aparelhos. Sem ela, o Tutio funciona completo."],
      [
        "O Windows disse que o app é desconhecido. É seguro?",
        `É o aviso do SmartScreen para apps novos que ainda não têm certificado pago. Clique em "Mais informações" e depois em "Executar assim mesmo". O código é aberto e cada versão é compilada pelo GitHub, à vista de todos, em <a href="${GITHUB}/releases">${GITHUB.replace("https://", "")}/releases</a>.`,
      ],
      ["Tem para Mac, Linux, TV ou celular?", "Tem para Windows e para celulares Android. Linux é o próximo; TV está nos planos. Mac ainda não."],
      ["Esqueci a senha. E agora?", 'Na tela de entrar, toque em "Esqueceu a senha?". Chega um código no seu e-mail para criar uma nova.'],
      ["Como peço ajuda ou aviso de um erro?", `No app, em Configurações › Sobre, toque em "Relatar por e-mail". Ou escreva para <a href="mailto:${CONTACT}">${CONTACT}</a>, ou abra uma issue no <a href="${GITHUB}/issues">GitHub</a>.`],
    ],
    closing: "Pronto para a próxima sessão?",
    footer: { privacy: "Privacidade", terms: "Termos", contact: "Contato", source: "Código-fonte", tagline: "Feito no Brasil, com código aberto." },
    privacyPath: "/privacidade",
    termsPath: "/termos",
  },
  en: {
    base: "/en/",
    other: { href: "/", label: "Português", lang: "pt-BR" },
    title: "Tutio: films and series from your add-ons, in a light app for Windows and Android",
    description:
      "Tutio brings films and series from your add-ons together in a light, good-looking app for Windows and Android. It picks the best source on its own, has a profile for everyone at home and shows no ads. Free and open source.",
    nav: { features: "Features", faq: "FAQ", download: "Download" },
    h1: "Set it up once. Then just press Watch.",
    lead: "Tutio is a free, light media center for Windows and Android phones that works with Stremio add-ons. It picks the best source on its own, switches when one fails and brings your add-ons to every device in the family. Not a single ad.",
    download: "Download for Windows",
    android: "Download for Android",
    github: "View the code",
    meta: "Free and open source, for Windows 10 and 11 (64-bit) and Android 7 or newer. On Windows, if it warns about an unrecognized app, click \"More info\", then \"Run anyway\". On Android, allow the install when your phone asks: the app isn't on the Play Store.",
    version: "Version",
    shotAlt: "Tutio's home screen, with a featured film and the Continue watching row",
    features: [
      {
        h: "Press play. It handles the rest.",
        p: "Tutio compares the sources from all your add-ons and starts with the best one: the quality you chose, with audio and subtitles in your language. If a source fails, it moves to the next without you noticing.",
        img: "home",
        alt: "Featured film on the home screen, with Watch and Library buttons",
      },
      {
        h: "A profile for everyone.",
        p: "One person installs the add-ons once, and every profile and device in the family gets them, with a lock so nobody breaks the setup. Up to eight profiles per home, each with its own library, progress and seen marks.",
        img: "profiles",
        alt: "Who's watching screen with four profiles",
      },
      {
        h: "Light on the PC and the phone.",
        p: "A small native app with no bundled browser: quick to open on the PC and easy on the phone. With a free account, your library and the spot in every episode follow you to your other devices. Without one, everything works the same and stays on this one.",
        img: "rows",
        alt: "Rows of this year's films and popular films",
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
      "No ads, no tracking and no data sales. Tutio doesn't know what you watch.",
      "The account is optional. With one, only profiles, the library, progress, seen marks, add-on addresses and which profile is the main one travel. Video sources never leave your device.",
      'Want out? Deleting the account in Settings erases everything at once. <a href="/en/privacy">Read the privacy policy</a>.',
    ],
    faqTitle: "Questions",
    faq: [
      ["Is Tutio free?", "Yes. It's free, open source (GPL-3.0) and has no ads or subscription."],
      [
        "Does Tutio come with films and series?",
        "No. Tutio is a player: content comes from the add-ons you install. It ships with free catalogs and subtitles (Cinemeta and OpenSubtitles). You choose any other add-ons and are responsible for what you watch.",
      ],
      ["Do I need an account?", "No. An account only syncs between devices. Without one, Tutio is complete."],
      [
        "Windows says the app is unrecognised. Is it safe?",
        `That's SmartScreen's notice for new apps without a paid certificate yet. Click "More info", then "Run anyway". The code is open and every version is built by GitHub in the open, at <a href="${GITHUB}/releases">${GITHUB.replace("https://", "")}/releases</a>.`,
      ],
      ["Is there a Mac, Linux, TV or phone version?", "Tutio runs on Windows and Android phones. Linux is next and TVs are planned. No Mac version yet."],
      ["I forgot my password.", 'On the sign-in screen, choose "Forgot your password?". A code arrives by email to set a new one.'],
      ["How do I get help or report a bug?", `In the app, go to Settings › About and tap "Report by email". Or write to <a href="mailto:${CONTACT}">${CONTACT}</a>, or open an issue on <a href="${GITHUB}/issues">GitHub</a>.`],
    ],
    closing: "Ready for movie night?",
    footer: { privacy: "Privacy", terms: "Terms", contact: "Contact", source: "Source code", tagline: "Made in Brazil, in the open." },
    privacyPath: "/en/privacy",
    termsPath: "/en/terms",
  },
};

const LEGAL = {
  "pt-BR": {
    privacy: {
      title: "Política de privacidade",
      body: `
<p>Esta política explica quais dados o Tutio usa, para quê e como você controla tudo. Ela vale para o app Tutio, para a conta de sincronização e para o site tutio.online.</p>
<h2>Quem cuida dos seus dados</h2>
<p>O Tutio é um projeto de código aberto mantido por um desenvolvedor independente no Brasil, que é o controlador dos dados para fins da Lei Geral de Proteção de Dados (LGPD). Contato e encarregado: <a href="mailto:${CONTACT}">${CONTACT}</a>.</p>
<h2>Sem conta</h2>
<p>Sem conta, nada do que você faz no Tutio sai do seu aparelho. O app conversa com os add-ons que você instalou (que recebem pedidos do seu aparelho, como qualquer site), verifica se há atualizações em tutio.online e no GitHub e, para mostrar nomes, sinopses, capas e trailers no seu idioma, pergunta ao TMDB (themoviedb.org), que recebe o código do título e o idioma, além do pedido do seu aparelho como qualquer site (dá para desligar em Ajustes, em "Títulos e capas no seu idioma"). Os trailers tocam a partir do YouTube, que recebe o pedido como qualquer site.</p>
<p>Quando o app pergunta se há versão nova, o site conta quantas vezes isso acontece por dia, separando Windows e Android. Só esse número é guardado: nem o endereço IP, nem o aparelho, nem nada que diferencie uma pessoa da outra. Serve para sabermos quantas instalações estão em uso.</p>
<h2>Com conta</h2>
<p>Se você criar uma conta, guardamos:</p>
<ul>
<li>seu e-mail e sua senha (a senha é guardada de forma criptografada e ninguém consegue lê-la);</li>
<li>o que sincroniza: perfis (nome, cor e avatar), biblioteca, progresso de cada vídeo, marcas de visto, endereços dos add-ons, qual é o perfil principal e se a trava dos add-ons está ligada (idioma, player, aparência e as outras preferências ficam só no aparelho);</li>
<li>o idioma do app, para mandar os e-mails da conta no seu idioma;</li>
<li>o endereço IP de quem cria uma conta, por até dois dias, para impedir cadastros em massa.</li>
</ul>
<p>Nunca guardamos as fontes dos vídeos, buscas, arquivos nem o que você assiste fora da sua biblioteca e do seu progresso.</p>
<h2>Para que usamos</h2>
<p>Só para fazer a sincronização funcionar, proteger o serviço contra abuso e mandar e-mails da própria conta (código para confirmar o cadastro, código para criar nova senha e aviso de senha alterada). Não há anúncios, venda de dados nem criação de perfil de consumo.</p>
<p>Bases legais (art. 7º da LGPD): execução do serviço que você pediu ao criar a conta (inciso V) e legítimo interesse na segurança do serviço (inciso IX), no caso do IP do cadastro.</p>
<h2>Com quem compartilhamos</h2>
<p>Usamos fornecedores que processam dados em nosso nome, sob contrato:</p>
<ul>
<li>Supabase: banco de dados e login da conta, em servidores nos Estados Unidos;</li>
<li>Resend: envio dos e-mails da conta;</li>
<li>Cloudflare: hospedagem do site tutio.online, com estatísticas de visita anônimas e sem cookies;</li>
<li>GitHub: hospedagem dos instaladores e das atualizações.</li>
</ul>
<p>Como alguns desses servidores ficam fora do Brasil, há transferência internacional de dados, feita com as garantias contratuais desses fornecedores (art. 33 da LGPD).</p>
<h2>Por quanto tempo</h2>
<p>Enquanto a conta existir. Ao apagar a conta em Ajustes, tudo o que estava guardado nela é apagado na hora. Cópias de segurança dos fornecedores podem manter dados por alguns dias antes de serem descartadas.</p>
<h2>Seus direitos</h2>
<p>Você pode, a qualquer momento: ver e corrigir seus dados no próprio app, levar seus dados com o backup em Configurações, apagar a conta em Configurações e pedir informações sobre o tratamento. Para qualquer pedido, escreva para <a href="mailto:${CONTACT}">${CONTACT}</a>. Você também pode reclamar na Autoridade Nacional de Proteção de Dados (ANPD).</p>
<h2>Crianças</h2>
<p>A conta deve ser criada por um adulto. Perfis de crianças ficam dentro da conta de um adulto, que decide o que é instalado.</p>
<h2>Mudanças</h2>
<p>Se esta política mudar de forma importante, avisaremos no app ou por e-mail antes de a mudança valer.</p>`,
    },
    terms: {
      title: "Termos de uso",
      body: `
<p>Ao usar o Tutio, você concorda com estes termos. Eles são curtos de propósito.</p>
<h2>O que o Tutio é</h2>
<p>O Tutio é um player que reúne, numa só tela, catálogos e vídeos fornecidos por add-ons de terceiros. O Tutio não hospeda, não fornece e não indexa filmes, séries ou qualquer outro conteúdo.</p>
<h2>Add-ons e conteúdo</h2>
<p>Você escolhe os add-ons que instala e é o único responsável pelo uso que faz deles e pelo conteúdo que acessa. Respeite os direitos autorais e as leis do seu país. O Tutio não tem relação com add-ons de terceiros nem controle sobre eles.</p>
<h2>Licença</h2>
<p>O Tutio é software livre, distribuído sob a licença GNU GPL versão 3 ou posterior. O código está em <a href="${GITHUB}">${GITHUB.replace("https://", "")}</a>. A marca e o logotipo do Tutio não fazem parte da licença do código.</p>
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
<p>Na medida permitida pela lei, o Tutio não se responsabiliza por danos causados pelo uso do app, por add-ons de terceiros ou pelo conteúdo acessado por meio deles. Nada aqui limita direitos que o Código de Defesa do Consumidor garante a você.</p>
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
<p>This policy explains which data Tutio uses, why, and how you control it. It covers the Tutio app, the sync account and the tutio.online website.</p>
<h2>Who looks after your data</h2>
<p>Tutio is an open source project kept by an independent developer in Brazil, who is the data controller under Brazil's data protection law (LGPD). Contact and data protection officer: <a href="mailto:${CONTACT}">${CONTACT}</a>.</p>
<h2>Without an account</h2>
<p>Without an account, nothing you do in Tutio leaves your device. The app talks to the add-ons you installed (which receive requests from your device, like any website), checks for updates at tutio.online and on GitHub and, to show names, synopses, posters and trailers in your language, asks TMDB (themoviedb.org), which gets the title's code and the language, plus your device's request like any website (you can turn this off in Settings, under "Titles and posters in your language"). Trailers play from YouTube, which gets the request like any website.</p>
<p>When the app asks whether there's a new version, the site counts how many times that happens each day, Windows and Android apart. Only that number is kept: no IP address, no device, nothing that tells one person from another. It tells us how many installs are in use.</p>
<h2>With an account</h2>
<p>If you create an account, we keep:</p>
<ul>
<li>your email and password (the password is stored encrypted and nobody can read it);</li>
<li>what syncs: profiles (name, colour and avatar), library, progress in each video, seen marks, add-on addresses, which profile is the main one and whether the add-on lock is on (language, player, appearance and the other preferences stay on the device);</li>
<li>the app language, so account emails arrive in it;</li>
<li>the IP address of whoever creates an account, for up to two days, to stop mass sign-ups.</li>
</ul>
<p>We never keep video sources, searches, files or anything you watch beyond your library and progress.</p>
<h2>What we use it for</h2>
<p>Only to make sync work, to protect the service from abuse and to send the account's own emails (a code to confirm the sign-up, a code to set a new password and a notice when it changes). There are no ads, no data sales and no profiling.</p>
<h2>Who we share it with</h2>
<p>We use providers that process data on our behalf, under contract:</p>
<ul>
<li>Supabase: account database and sign-in, on servers in the United States;</li>
<li>Resend: sending account emails;</li>
<li>Cloudflare: hosting tutio.online, with anonymous, cookie-free visit statistics;</li>
<li>GitHub: hosting installers and updates.</li>
</ul>
<h2>How long</h2>
<p>For as long as the account exists. Deleting the account in Settings erases everything stored for it at once. Providers' backups may keep data for a few days before it's discarded.</p>
<h2>Your rights</h2>
<p>At any time you can see and correct your data in the app, take it with you through the backup in Settings, delete the account in Settings and ask how it's handled. For any request, write to <a href="mailto:${CONTACT}">${CONTACT}</a>.</p>
<h2>Children</h2>
<p>Accounts must be created by an adult. Children's profiles live inside an adult's account, who decides what gets installed.</p>
<h2>Changes</h2>
<p>If this policy changes in an important way, we'll say so in the app or by email before it applies.</p>`,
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
<p>Tutio is free software, released under the GNU GPL version 3 or later. The code is at <a href="${GITHUB}">${GITHUB.replace("https://", "")}</a>. The Tutio name and logo are not part of the code licence.</p>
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

function page(lang, { path, title, description, body, alternate }) {
  const t = L[lang];
  const alt = alternate
    ? `<link rel="alternate" hreflang="${lang}" href="${SITE}${path}">\n<link rel="alternate" hreflang="${t.other.lang}" href="${SITE}${alternate}">`
    : "";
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
<meta property="og:title" content="${esc(title)}">
<meta property="og:description" content="${esc(description)}">
<meta property="og:url" content="${SITE}${path}">
<meta property="og:image" content="${SITE}/img/og.jpg">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="/favicon.png" type="image/png">
<link rel="preload" href="/fonts/outfit-latin-wght-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/style.css">
</head>
<body>
<a class="skip" href="#main">${lang === "en" ? "Skip to content" : "Pular para o conteúdo"}</a>
<header class="top">
  <div class="wrap">
    <a class="brand" href="${t.base}"><img src="/img/mark-dark.png" alt="" width="30" height="30">Tutio</a>
    <nav aria-label="${lang === "en" ? "Main" : "Principal"}">
      <a href="${t.base}#recursos">${t.nav.features}</a>
      <a href="${t.base}#perguntas">${t.nav.faq}</a>
      <a href="${alternate ?? t.other.href}" hreflang="${t.other.lang}" lang="${t.other.lang}">${t.other.label}</a>
      <a class="btn small primary" href="/download">${t.nav.download}</a>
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
      <a href="${t.privacyPath}">${t.footer.privacy}</a>
      <a href="${t.termsPath}">${t.footer.terms}</a>
      <a href="mailto:${CONTACT}">${t.footer.contact}</a>
      <a href="${GITHUB}">${t.footer.source}</a>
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

function shot(name, alt, eager = false) {
  return `<figure class="shot" style="--glow:url(/img/${name}-800.webp)">
  <img src="/img/${name}.webp" srcset="/img/${name}-800.webp 800w, /img/${name}.webp 1600w" sizes="(max-width: 860px) 100vw, 1240px" width="1600" height="1000" alt="${esc(alt)}"${eager ? ' fetchpriority="high"' : ' loading="lazy" decoding="async"'}>
</figure>`;
}

function home(lang) {
  const t = L[lang];
  const cta = `<div class="cta">
      <a class="btn primary" href="/download">${DL_ICON}${t.download}</a>
      <a class="btn" href="/download/android">${DL_ICON}${t.android}</a>
      <a class="btn" href="${GITHUB}">${t.github}</a>
    </div>`;
  const body = `
<section class="hero">
  <div class="wrap">
    <h1>${t.h1}</h1>
    <p class="lead">${t.lead}</p>
    ${cta}
    <p class="meta">${t.meta} <span data-version="${t.version}"></span></p>
    ${shot("home", t.shotAlt, true)}
  </div>
</section>
<section id="recursos" class="wrap features" aria-label="${t.nav.features}">
${t.features
  .slice(1)
  .map(
    (f) => `  <article class="feature">
    <div class="copy"><h2>${f.h}</h2><p>${f.p}</p></div>
    ${shot(f.img, f.alt)}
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
<section class="wrap privacy">
  <h2 class="section-title">${t.privacyTitle}</h2>
  <div>${t.privacy.map((p) => `<p>${p}</p>`).join("")}</div>
</section>
<section id="perguntas" class="wrap faq">
  <h2 class="section-title">${t.faqTitle}</h2>
  <div>
${t.faq.map(([q, a]) => `    <details><summary>${q}</summary><p>${a}</p></details>`).join("\n")}
  </div>
</section>
<section class="closing">
  <div class="wrap">
    <h2>${t.closing}</h2>
    ${cta.replace('<div class="cta">', '<div class="cta">')}
  </div>
</section>`;
  return page(lang, { path: t.base, title: t.title, description: t.description, body, alternate: L[lang].other.href });
}

function legal(lang, kind) {
  const t = L[lang];
  const doc = LEGAL[lang][kind];
  const path = kind === "privacy" ? t.privacyPath : t.termsPath;
  const other = lang === "en" ? L["pt-BR"] : L.en;
  const alternate = kind === "privacy" ? other.privacyPath : other.termsPath;
  const updated = lang === "en" ? `Last updated ${UPDATED.en}.` : `Atualizada em ${UPDATED["pt-BR"]}.`;
  const body = `<article class="legal"><div class="wrap"><h1>${doc.title}</h1><p class="updated">${updated}</p>${doc.body}</div></article>`;
  return page(lang, { path, title: `${doc.title} | Tutio`, description: doc.title, body, alternate });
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
write(
  "404.html",
  page("pt-BR", {
    path: "/404",
    title: "Página não encontrada | Tutio",
    description: "Página não encontrada",
    body: `<article class="legal"><div class="wrap"><h1>Esta página não existe.</h1><p class="updated">O endereço pode ter mudado. <a href="/">Voltar para o início</a> ou <a href="/download">baixar o Tutio</a>.</p></div></article>`,
  }),
);
write(
  "sitemap.xml",
  `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${["/", "/en/", "/privacidade", "/termos", "/en/privacy", "/en/terms"].map((p) => `  <url><loc>${SITE}${p}</loc></url>`).join("\n")}
</urlset>
`,
);
write("robots.txt", `User-agent: *\nAllow: /\nSitemap: ${SITE}/sitemap.xml\n`);
console.log("site/dist ready");
