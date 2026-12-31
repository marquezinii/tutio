// The help page (/ajuda, /en/help). Every step here is what the app does today: the journeys and
// rules in docs/product/jornadas-regras-estados.md, with the app's own labels (packages/ui i18n).
// When a label or a rule changes, change it here too.
export const HELP = {
  "pt-BR": {
    title: "Ajuda",
    lead: "Tudo o que você precisa para instalar, configurar e assistir, do primeiro addon à família inteira.",
    description: "Como instalar addons, importar do Stremio ou do Nuvio, montar os perfis da família, usar a conta e resolver problemas no Tutio.",
    toc: "Nesta página",
    more: 'Não achou? Escreva para <a href="mailto:{contact}">{contact}</a> ou veja as <a href="/#perguntas">perguntas frequentes</a>.',
    sections: [
      {
        id: "primeiros-passos",
        h: "Primeiros passos",
        body: `
<p>Na primeira abertura, o Tutio oferece criar uma conta, entrar, continuar sem conta ou trazer seus dados do Nuvio ou do Stremio. Nada é obrigatório: dá para criar a conta depois, em Ajustes.</p>
<p>O idioma segue o do aparelho e o primeiro perfil já vem com nome e avatar. Em segundo plano, o Tutio instala o Cinemeta (capas, sinopses e listas) e o OpenSubtitles (legendas), para a tela inicial não abrir vazia.</p>
<p>Esses dois não trazem vídeos. Enquanto nenhum addon de fontes estiver instalado, a tela inicial mostra o aviso <b>Ainda não dá para assistir</b>, com os atalhos para importar ou instalar um addon.</p>`,
      },
      {
        id: "instalar-addon",
        h: "Instalar um addon",
        body: `
<ol>
<li>Abra <b>Addons</b>.</li>
<li>Cole o link que termina em <code>manifest.json</code> (o que o site do addon dá para instalar no Stremio).</li>
<li>Toque em <b>Instalar</b>.</li>
</ol>
<p>Um addon lento ou fora do ar nunca trava a tela: cada um tem o seu tempo, e os resultados chegam aos poucos.</p>
<p>A ordem da lista é a prioridade: o primeiro addon com detalhes de um título é o que preenche a página dele. Remover pede um segundo toque, porque o endereço costuma ter uma chave pessoal difícil de achar de novo. Instalar o mesmo addon com um endereço novo (outra chave, outras opções) substitui o antigo na mesma posição.</p>
<p>Em <b>Addons recomendados</b> estão addons grátis e sem pirataria: catálogos, legendas e filmes em domínio público. Você escolhe os outros e é responsável pelo que assiste.</p>`,
      },
      {
        id: "importar",
        h: "Trazer tudo do Stremio ou do Nuvio",
        body: `
<p>A importação está nas boas-vindas, em Addons (<b>Usava outro app? Importe seus addons.</b>) e em Ajustes › Seus dados (<b>Importar do Nuvio ou Stremio</b>).</p>
<ul>
<li><b>Nuvio:</b> lido direto da pasta do Nuvio no seu computador, sem login nem internet. Vêm perfis, progresso, já vistos, biblioteca e addons ligados. Você escolhe manter cada perfil do Nuvio separado ou juntar tudo no perfil em uso. Logins e chaves de serviços não são copiados.</li>
<li><b>Stremio:</b> você entra com a conta do Stremio uma única vez, só para ler os addons e a biblioteca. O Tutio não guarda a senha. Os já vistos vêm só de filmes, e tudo vai para o perfil em uso.</li>
</ul>
<p>Antes de confirmar, aparece um resumo do que será importado. Importar soma ao que já existe e nunca apaga nada.</p>`,
      },
      {
        id: "fontes",
        h: "Como o Tutio escolhe a fonte",
        body: `
<p>Quando você aperta Assistir, o modo automático pergunta a todos os addons ao mesmo tempo e dá uma nota a cada fonte. Pesam, nesta ordem: a fonte poder funcionar (o episódio certo, um torrent com pares, nada de gravação de cinema), a qualidade e o idioma que você pediu, o que este aparelho já aprendeu (com cada addon e cada fonte, na rede em que você está, e com as fontes que você escolhe à mão) e, nas séries, continuar na mesma versão do episódio anterior.</p>
<p>Ele começa pela melhor. Se ela falhar, você vê <b>Essa fonte não funcionou. Tentando outra…</b> e ele passa para a próxima sem perguntar, anotando a falha.</p>
<ul>
<li>Para escolher uma vez, toque em <b>Escolher a fonte eu mesmo</b> na página do título.</li>
<li>Para escolher sempre, mude <b>Fontes</b> para <b>Manual</b> em Ajustes: aparece a lista de fontes, agrupada por addon.</li>
<li>Os idiomas ficam em Ajustes: <b>Idioma do áudio</b>, em Reprodução, e <b>Idioma das legendas</b>, em Legendas.</li>
<li>Para o Tutio esquecer o que aprendeu neste aparelho, use <b>Zerar histórico das fontes</b> em Ajustes.</li>
</ul>`,
      },
      {
        id: "familia",
        h: "Família e perfis",
        body: `
<p>Cada casa tem até oito perfis, e cada perfil tem a sua biblioteca, o seu progresso e as suas marcas de visto. Com mais de um perfil, o Tutio pergunta <b>Quem está assistindo?</b> uma vez a cada abertura.</p>
<p>Os addons são da conta, não do perfil: os mesmos, na mesma ordem, para todos os perfis e aparelhos. Uma pessoa instala, todo mundo usa.</p>
<p>Para ninguém bagunçar, ligue a <b>trava dos addons</b> em <a href="/conta">Minha conta</a>, no site. Com ela, só o perfil principal instala, remove, liga ou reordena addons; os outros usam e veem quem os gerencia. Qualquer perfil continua podendo criar um perfil novo. O perfil principal não pode ser apagado.</p>
<p>Cada pessoa escolhe o seu idioma, o áudio e o jeito das legendas em Ajustes, no grupo do seu perfil, ou em <a href="/conta">Minha conta</a>: vale para ela em todos os aparelhos e não muda nada para os outros. Em Minha conta também dá para ver, baixar e limpar o que cada perfil assistiu.</p>
<p>Também em <a href="/conta">Minha conta</a> você põe um <b>PIN</b> de 4 a 6 números num perfil (o app pede antes de abri-lo) e marca um perfil como <b>infantil</b> (só títulos para crianças, sem mexer em addons nem em outros perfis). Os aparelhos recebem a mudança na próxima sincronização. Tudo isso precisa de conta: sem ela, não há trava, PIN nem perfil infantil.</p>`,
      },
      {
        id: "conta",
        h: "Conta e sincronização",
        body: `
<p>A conta é opcional e grátis. Crie em Ajustes › <b>Conta e sincronização</b>. Em cada aparelho, instale o Tutio e entre na mesma conta: perfis, addons, biblioteca e o ponto de cada vídeo chegam sozinhos, e um episódio pausado no PC continua no celular no segundo exato.</p>
<p>Viajam com a conta só os perfis (com o PIN de cada um, guardado só como hash, e se é infantil), o que cada um escolheu de idioma, áudio, legendas, próximo episódio e pular aberturas, a biblioteca, as listas, o progresso, as marcas de visto, o tempo assistido, os endereços dos addons, qual é o perfil principal e se a trava dos addons está ligada. As fontes dos vídeos, a qualidade, o som, a aparência e o histórico das fontes ficam no aparelho.</p>
<ul>
<li><b>Esqueceu a senha?</b> Na tela de entrar, toque em "Esqueceu a senha?". Chega um código no seu e-mail para criar uma nova.</li>
<li><b>Sair da conta</b> tira deste aparelho o que é da conta; a conta continua guardando tudo. No Windows, uma cópia fica na pasta do Tutio por 30 dias, como último recurso.</li>
<li><b>Tirar um aparelho</b> que você vendeu, perdeu ou não usa mais: em <a href="/conta">Minha conta</a> › Aparelhos. Ele para de sincronizar em até uma hora e pede para entrar de novo; o que já está nele continua lá.</li>
<li><b>Trocar o e-mail</b> ou <b>a senha</b> e <b>excluir a conta</b> ficam em <a href="/conta">Minha conta</a> › Segurança, como na Netflix. Trocar o e-mail pede um código do endereço antigo e um do novo. Excluir apaga tudo na nuvem na hora; o que está nos aparelhos fica, e eles pedem para entrar de novo (saindo da conta neles, seguem sem conta).</li>
<li><b>Sem conta</b>, use <b>Exportar backup</b> e <b>Restaurar backup</b> em Ajustes › Seus dados. Restaurar soma ao que já existe.</li>
</ul>`,
      },
      {
        id: "navegador",
        h: "Tutio no navegador",
        body: `
<p>Em <a href="{webapp}">app.tutio.online</a> o Tutio abre sem instalar nada, no computador ou no celular. Entre na sua conta e os perfis, os addons, a biblioteca e o ponto de cada vídeo chegam como em qualquer aparelho. Funciona melhor no Chrome e no Edge.</p>
<ul>
<li><b>O que toca:</b> links diretos nos formatos que o navegador entende. Torrents e formatos como HEVC e DTS só tocam no app para Windows ou Android; o modo automático já deixa essas fontes de fora.</li>
<li><b>Uma aba por vez:</b> se o Tutio já estiver aberto em outra, a nova oferece <b>Usar aqui</b>.</li>
<li><b>Sem conta</b>, tudo fica guardado naquele navegador e some se você limpar os dados do site. Janelas anônimas podem não deixar o Tutio guardar nada.</li>
<li><b>Importar do Nuvio</b> só dá no app para Windows, que lê a pasta dele. Do Stremio, dá no navegador também.</li>
</ul>`,
      },
      {
        id: "atualizacoes",
        h: "Atualizações",
        body: `
<p>O Tutio se atualiza sozinho. Ele procura versões novas pouco depois de abrir e depois a cada seis horas, baixa em segundo plano e confere a assinatura de cada versão antes de instalar. Nunca instala no meio de um vídeo: no Windows, instala quando você fecha o Tutio; no Android, quando ele vai para segundo plano.</p>
<p>O app para Android está em pausa: continua funcionando, mas por enquanto só recebe uma versão nova se for para corrigir algo grave. No celular, o <a href="{webapp}">Tutio no navegador</a> recebe todas as novidades.</p>
<p>No Android, as versões novas baixam pelo Wi‑Fi. Na primeira vez, o celular pode pedir permissão para o Tutio se atualizar: ative <b>Permitir desta fonte</b> na tela que abrir. Em celulares Samsung, se essa opção não ativar, o motivo pode ser o Bloqueador automático, em Configurações › Segurança e privacidade.</p>
<p>Para procurar na hora, use <b>Procurar atualizações</b> em Ajustes › Atualizações.</p>`,
      },
      {
        id: "problemas",
        h: "Quando algo dá errado",
        body: `
<dl>
<dt>Ainda não dá para assistir</dt>
<dd>Nenhum addon instalado tem fontes. Importe os seus do Stremio ou do Nuvio, ou instale um addon.</dd>
<dt>Nenhum addon tem uma fonte para este título.</dt>
<dd>Os seus addons não têm esse título. Toque em <b>Gerenciar addons</b> para instalar outro.</dd>
<dt>Nenhuma das fontes testadas funcionou agora.</dt>
<dd>Todas falharam desta vez. Toque em <b>Escolher outra fonte</b> para ver a lista, ou tente de novo mais tarde.</dd>
<dt>O Windows diz que o app é desconhecido</dt>
<dd>É o aviso do SmartScreen para apps novos sem certificado pago. Clique em "Mais informações" e em "Executar assim mesmo".</dd>
<dt>Achei um erro</dt>
<dd>Em Ajustes › Sobre, toque em <b>Relatar um problema por e-mail</b>, escreva para <a href="mailto:{contact}">{contact}</a> ou abra uma issue no <a href="{github}/issues">GitHub</a>.</dd>
</dl>`,
      },
    ],
  },
  en: {
    title: "Help",
    lead: "Everything you need to install, set up and watch, from the first add-on to the whole family.",
    description: "How to install add-ons, import from Stremio or Nuvio, set up the family's profiles, use the account and fix problems in Tutio.",
    toc: "On this page",
    more: 'Didn\'t find it? Write to <a href="mailto:{contact}">{contact}</a> or see the <a href="/en/#perguntas">questions</a>.',
    sections: [
      {
        id: "first-steps",
        h: "First steps",
        body: `
<p>The first time it opens, Tutio offers to create an account, sign in, continue without one or bring your data over from Nuvio or Stremio. None of it is required: you can create an account later, in Settings.</p>
<p>The language follows your device's and the first profile comes with a name and an avatar. In the background, Tutio installs Cinemeta (artwork, synopses and lists) and OpenSubtitles (subtitles), so the home screen doesn't open empty.</p>
<p>Neither brings videos. Until a source add-on is installed, the home screen shows <b>Nothing will play yet</b>, with shortcuts to import or install an add-on.</p>`,
      },
      {
        id: "install-addon",
        h: "Installing an add-on",
        body: `
<ol>
<li>Open <b>Add-ons</b>.</li>
<li>Paste the URL of the add-on's <code>manifest.json</code> (the address the add-on's site gives you to install it in Stremio).</li>
<li>Tap <b>Install</b>.</li>
</ol>
<p>A slow or broken add-on never freezes the screen: each one gets its own time, and results arrive as they come.</p>
<p>The list's order is its priority: the first add-on with a title's details fills in its page. Removing takes a second tap, because the address often carries a personal key that's hard to find again. Installing the same add-on at a new address (another key, other options) replaces the old one in the same place.</p>
<p><b>Recommended add-ons</b> are free and piracy-free: catalogs, subtitles and public-domain films. You choose any others and are responsible for what you watch.</p>`,
      },
      {
        id: "import",
        h: "Bringing everything from Stremio or Nuvio",
        body: `
<p>Importing is in the welcome screen, in Add-ons (<b>Used another app? Import your add-ons.</b>) and in Settings › Your data (<b>Import from Nuvio or Stremio</b>).</p>
<ul>
<li><b>Nuvio:</b> read straight from Nuvio's folder on your computer, with no sign-in and no internet. Profiles, progress, seen marks, library and enabled add-ons come over. You choose to keep each Nuvio profile apart or put everything in the profile in use. Sign-ins and service keys aren't copied.</li>
<li><b>Stremio:</b> you sign in with your Stremio account once, only to read the add-ons and the library. Tutio doesn't keep the password. Seen marks come only for films, and everything goes to the profile in use.</li>
</ul>
<p>Before you confirm, a summary shows what will be imported. Importing adds to what's there and never deletes anything.</p>`,
      },
      {
        id: "sources",
        h: "How Tutio picks the source",
        body: `
<p>When you press Watch, automatic mode asks all your add-ons at once and scores every source. In this order, it weighs: whether the source can work (the right episode, a torrent with peers, no cinema recording), the quality and language you asked for, what this device has learned (about each add-on and each source, on the network you are on, and from the sources you pick by hand) and, for series, staying with the release of the previous episode.</p>
<p>It starts with the best. If that fails, you see <b>That source didn't work. Trying another…</b> and it moves to the next without asking, noting the failure.</p>
<ul>
<li>To pick once, tap <b>Pick a source myself</b> on the title's page.</li>
<li>To always pick, set <b>Sources</b> to <b>Manual</b> in Settings: you get the list of sources, grouped by add-on.</li>
<li>The languages are in Settings: <b>Audio language</b>, under Playback, and <b>Subtitle language</b>, under Subtitles.</li>
<li>To make Tutio forget what it learned on this device, use <b>Reset source history</b> in Settings.</li>
</ul>`,
      },
      {
        id: "family",
        h: "Family and profiles",
        body: `
<p>Each home has up to eight profiles, and each profile has its own library, progress and seen marks. With more than one profile, Tutio asks <b>Who's watching?</b> once each time it opens.</p>
<p>Add-ons belong to the account, not the profile: the same ones, in the same order, for every profile and device. One person installs, everyone uses.</p>
<p>So nobody breaks the setup, turn on the <b>add-on lock</b> in <a href="/en/account">My account</a>, on the website. Then only the main profile installs, removes, turns on or reorders add-ons; the others use them and see who manages them. Any profile can still create a new profile. The main profile can't be deleted.</p>
<p>Each person picks their language, audio and how subtitles look in Settings, in their profile's group, or in <a href="/en/account">My account</a>: it holds for them on every device and changes nothing for anyone else. My account also shows what each profile watched, to download or clear.</p>
<p>Also in <a href="/en/account">My account</a> you give a profile a <b>PIN</b> of 4 to 6 digits (the app asks for it before opening the profile) and make a profile a <b>kids</b> profile (children's titles only, no changing add-ons or other profiles). Devices get the change on their next sync. All of this needs an account: without one there's no lock, PIN or kids profile.</p>`,
      },
      {
        id: "account",
        h: "Account and sync",
        body: `
<p>The account is optional and free. Create one in Settings › <b>Account and sync</b>. On each device, install Tutio and sign in to the same account: profiles, add-ons, library and the spot in every video arrive on their own, and an episode paused on the PC picks up on the phone at the exact second.</p>
<p>Only profiles (with each one's PIN, kept only as a hash, and whether it's a kids profile), what each one chose for language, audio, subtitles, the next episode and skipping intros, the library, lists, progress, seen marks, time watched, add-on addresses, which profile is the main one and whether the add-on lock is on travel with the account. Video sources, quality, sound, appearance and the source history stay on the device.</p>
<ul>
<li><b>Forgot your password?</b> On the sign-in screen, choose "Forgot your password?". A code arrives by email to set a new one.</li>
<li><b>Signing out</b> removes the account's data from this device; the account keeps all of it. On Windows a copy stays in Tutio's own folder for 30 days, as a last resort.</li>
<li><b>Signing out a device</b> you sold, lost or no longer use: in <a href="/en/account">My account</a> › Devices. It stops syncing within an hour and asks to sign in again; what's already on it stays there.</li>
<li><b>Changing the email</b> or <b>the password</b> and <b>deleting the account</b> are in <a href="/en/account">My account</a> › Security, as on Netflix. Changing the email takes a code from the old address and one from the new. Deleting erases everything in the cloud at once; what's on your devices stays, and they ask to sign in again (signing out on them, they go on without an account).</li>
<li><b>Without an account</b>, use <b>Export backup</b> and <b>Restore backup</b> in Settings › Your data. Restoring adds to what's there.</li>
</ul>`,
      },
      {
        id: "browser",
        h: "Tutio in the browser",
        body: `
<p>At <a href="{webapp}">app.tutio.online</a> Tutio opens with nothing to install, on a computer or a phone. Sign in to your account and your profiles, add-ons, library and the spot in every video arrive as on any device. It works best in Chrome and Edge.</p>
<ul>
<li><b>What it plays:</b> direct links in the formats the browser understands. Torrents and formats like HEVC and DTS play only in the Windows and Android apps; automatic mode already leaves those sources out.</li>
<li><b>One tab at a time:</b> if Tutio is already open in another, the new one offers <b>Use here</b>.</li>
<li><b>Without an account</b>, everything is kept in that browser and goes if you clear the site's data. Private windows may not let Tutio keep anything.</li>
<li><b>Importing from Nuvio</b> only works in the Windows app, which reads its folder. From Stremio, it works in the browser too.</li>
</ul>`,
      },
      {
        id: "updates",
        h: "Updates",
        body: `
<p>Tutio updates itself. It looks for new versions shortly after it opens and every six hours after that, downloads in the background and checks each version's signature before installing. It never installs in the middle of a video: on Windows it installs when you close Tutio; on Android, when it goes to the background.</p>
<p>The Android app is on pause: it keeps working, but for now gets a new version only to fix something serious. On a phone, <a href="{webapp}">Tutio in the browser</a> gets everything new.</p>
<p>On Android, new versions download over Wi‑Fi. The first time, your phone may ask permission for Tutio to update itself: turn on <b>Allow from this source</b> on the screen that opens. On Samsung phones, if that switch won't turn on, Auto Blocker may be why, under Settings › Security and privacy.</p>
<p>To check right away, use <b>Check for updates</b> in Settings › Updates.</p>`,
      },
      {
        id: "problems",
        h: "When something goes wrong",
        body: `
<dl>
<dt>Nothing will play yet</dt>
<dd>No installed add-on has sources. Import yours from Stremio or Nuvio, or install an add-on.</dd>
<dt>No add-on has a source for this title.</dt>
<dd>Your add-ons don't have that title. Tap <b>Manage add-ons</b> to install another.</dd>
<dt>None of the sources tried would play right now.</dt>
<dd>They all failed this time. Tap <b>Choose another source</b> to see the list, or try again later.</dd>
<dt>Windows says the app is unrecognised</dt>
<dd>That's SmartScreen's notice for new apps without a paid certificate. Click "More info", then "Run anyway".</dd>
<dt>I found a bug</dt>
<dd>In Settings › About, tap <b>Report a problem by email</b>, write to <a href="mailto:{contact}">{contact}</a> or open an issue on <a href="{github}/issues">GitHub</a>.</dd>
</dl>`,
      },
    ],
  },
};
