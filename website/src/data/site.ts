export type Lang = 'en' | 'fr';

export const repo = 'https://github.com/MarcDownHQ/rocket-vibe';

const base = import.meta.env.BASE_URL.replace(/\/?$/, '/');
export const asset = (path: string) => base + path.replace(/^\//, '');
export const routes = { en: base, fr: `${base}fr/` } as const;

export type PlatformId = 'linux' | 'windows' | 'macos' | 'android';

/** Which file of which release each platform's buttons point at, by the end of its name. */
export const files: Record<PlatformId, { release: 'desktop' | 'mobile'; ending: string; label: string; labelFr?: string }[]> = {
  linux: [
    { release: 'desktop', ending: '-linux-x86_64.AppImage', label: 'AppImage' },
    { release: 'desktop', ending: '-linux-x86_64.deb', label: '.deb' },
    { release: 'desktop', ending: '-linux-x86_64.rpm', label: '.rpm' },
    { release: 'desktop', ending: '-linux-x86_64.pkg.tar.zst', label: 'Arch' },
  ],
  windows: [
    { release: 'desktop', ending: '-windows-x86_64-setup.exe', label: 'Installer', labelFr: 'Installeur' },
    { release: 'desktop', ending: '-windows-x86_64.zip', label: 'zip' },
  ],
  macos: [
    { release: 'desktop', ending: '-macos-swiftui-arm64.dmg', label: 'SwiftUI' },
    { release: 'desktop', ending: '-macos-arm64.dmg', label: 'GPUI' },
  ],
  android: [{ release: 'mobile', ending: '.apk', label: 'APK' }],
};

export const lineIds = ['vibez', 'rocket', 'matter', 'kchat'] as const;
export type LineId = (typeof lineIds)[number];

export type Chat = { room: string; who: string; text: string };

export const extraIds = ['slack', 'teams', 'whatsapp'] as const;
export type ExtraId = (typeof extraIds)[number];
type Line = { name: string; note: string; room: string; chats: Chat[] };

const en = {
  title: 'RocketVibe: every chat, one little rocket',
  description:
    'Rocket.Chat, Mattermost, kChat and Vibez accounts in one native app for Linux, Windows, macOS and Android. And Vibez, a Rust chat server with MLS end-to-end encryption and voice.',
  switchTitle: 'Version française',
  darkMode: 'Dark mode',
  nav: { lines: 'Networks', offline: 'Offline', download: 'Download', server: 'Server', source: 'Source' },
  locale: 'en-GB',

  headline: ['Every chat,', 'one little', 'rocket.'],
  lede: 'Your Rocket.Chat, Mattermost, kChat and Vibez accounts in one native app for Linux, Windows, macOS and Android. Every account stays connected, even the ones you are not looking at.',
  downloadFor: 'Download for',
  download: 'Download',
  otherPlatforms: 'All platforms',

  shot: 'RocketVibe on Linux, signed in to a Rocket.Chat server: the room list on the left, the launch-pad channel open on the right.',
  shotCaption: 'The desktop app on Linux, signed in to a Rocket.Chat server. Real screenshot.',
  arriving: 'Messages arriving from four networks',

  tunnel: {
    beats: [
      ['Reads without a network', 'Rooms and history live on your device. The app opens and scrolls with no connection at all.'],
      ['Writes without one too', 'What you send offline waits in a queue, in order, each message marked with a clock.'],
      ['Catches up by itself', 'When the network is back, the queue leaves on its own and every account fetches what it missed.'],
    ] as [string, string][],
    online: 'Connected',
    offline: 'No network',
    waiting: ['1 message waiting', '{n} messages waiting'] as [string, string],
    back: 'Back online, caught up',
    room: '#launch-pad',
    before: [
      { who: 'Hugo', text: 'Build is green on all three platforms.' },
      { who: 'Léa', text: 'Changelog draft is up.' },
    ],
    mine: ['Boarding the train, signal is about to drop.', 'Read the changelog in the tunnel. Two typos, fixed.', 'Ship it whenever you are ready 🚀'],
    after: [{ who: 'Léa', text: 'Tagged. Welcome back!' }],
    you: 'You',
    sent: 'Sent',
    queued: 'Waiting for the network',
    label: 'A conversation that keeps going while the network drops',
  },

  lines: {
    rocket: {
      name: 'Rocket.Chat',
      note: 'Self-hosted Rocket.Chat 8 or later, with threads, reactions, pins, encrypted rooms and Jitsi calls.',
      room: '#infra',
      chats: [
        { room: '#infra', who: 'Hugo', text: 'Nightly backup done in 4 minutes.' },
        { room: '#infra', who: 'Inès', text: 'Who has the pager this weekend?' },
        { room: '#infra', who: 'Hugo', text: 'Disk on db-2 is at 81 %, I am on it.' },
        { room: '#infra', who: 'Sam', text: 'Merged. Thanks for the review!' },
      ],
    },
    matter: {
      name: 'Mattermost',
      note: 'Mattermost servers, with their teams as sections and the threads you follow in one inbox.',
      room: 'Design',
      chats: [
        { room: 'Design', who: 'Maëlle', text: 'New mockups are in the thread.' },
        { room: 'Design', who: 'Tom', text: 'Standup moves to 10:15 today.' },
        { room: 'Design', who: 'Maëlle', text: 'Can we keep the rounded corners?' },
      ],
    },
    vibez: {
      name: 'Vibez',
      note: 'Our own server. Every room end-to-end encrypted with MLS, voice channels, calls that ring.',
      room: '#launch-pad',
      chats: [
        { room: '#launch-pad', who: 'Zoé', text: '0.34 is signed and out.' },
        { room: '#launch-pad', who: 'Noé', text: 'Voice lounge in five?' },
        { room: '#launch-pad', who: 'Léa', text: 'I will bring the changelog.' },
        { room: '#launch-pad', who: 'Zoé', text: 'The updater refused my bad build. Good.' },
      ],
    },
    kchat: {
      name: 'kChat',
      note: 'Infomaniak’s Mattermost: sign in with your Infomaniak account and get every team server it holds.',
      room: 'general',
      chats: [
        { room: 'general', who: 'Claire', text: 'Invoices for November are sent.' },
        { room: 'general', who: 'Yann', text: 'Lunch at 12:30?' },
        { room: 'general', who: 'Claire', text: 'The kMeet link is pinned.' },
      ],
    },
  } as Record<LineId, Line>,

  extras: {
    slack: {
      name: 'Slack',
      note: 'Signed in through Slack’s own page. Rooms, threads, files, reactions and huddles, kept live.',
      room: '#general',
      chats: [
        { room: '#general', who: 'Ana', text: 'Retro moved to Thursday.' },
        { room: '#general', who: 'Ben', text: 'Huddle in five?' },
      ],
    },
    teams: {
      name: 'Microsoft Teams',
      note: 'Signed in with a Microsoft device code. Chats and channels with their unread state, history and live messages.',
      room: 'Marketing',
      chats: [
        { room: 'Marketing', who: 'Chloé', text: 'Deck is in the channel files.' },
        { room: 'Marketing', who: 'Omar', text: 'Approved, thanks!' },
      ],
    },
    whatsapp: {
      name: 'WhatsApp',
      note: 'Linked as a device, like WhatsApp Desktop. The engine runs on your machine; nothing goes through a Vibez server.',
      room: 'Family',
      chats: [
        { room: 'Family', who: 'Mum', text: 'Sunday lunch at ours?' },
        { room: 'Family', who: 'Jules', text: 'I bring dessert 🍰' },
      ],
    },
  } as Record<ExtraId, Line>,
  unlock: {
    title: 'Developer mode unlocked',
    text: 'Slack, Microsoft Teams and WhatsApp are experimental in the apps too. To show them there, activate the rocket on the sign-in screen nine times in a row.',
    hide: 'Hide experimental networks',
    close: 'Close',
    tag: 'Experimental',
    hint: 'Psst... Ever played Contra?',
  },

  linesTitle: 'Four networks, one app',
  linesTitleUnlocked: 'Seven networks, one app',
  linesLede: 'Add as many accounts as you have, on any mix of servers. Each one keeps its own connection, notifications and calls.',

  featuresTitle: 'Made for the day the network drops',
  features: [
    ['Every account stays awake', 'Accounts you are not looking at keep their connection, so their messages notify and their calls ring.'],
    ['Threads have an inbox', 'Every thread you follow in one list, with its own unread count.'],
    ['Calls and voice notes', 'Voice and video calls, voice channels on Vibez, voice notes everywhere.'],
    ['Later, not now', 'Scheduled messages, reminders, notes, pins and stars.'],
    ['Signed updates', 'The desktop updates itself and refuses any release whose signature fails.'],
    ['Encrypted rooms', 'Rocket.Chat end-to-end encrypted rooms, files included, once you unlock your key.'],
  ],

  downloadTitle: 'Get the app',
  downloadLede: 'The same app on every device. Each one gets the same features, and your accounts look and work the same way everywhere.',
  released: (d: string) => `Released ${d}`,
  platforms: {
    linux: { name: 'Linux', note: 'The AppImage needs Vulkan or OpenGL 4. No installation required.' },
    windows: { name: 'Windows', note: 'Installs for your user, no administrator rights.' },
    macos: { name: 'macOS', note: 'Apple Silicon, macOS 15 or later. Signed and notarized. SwiftUI or GPUI, your pick.' },
    android: { name: 'Android', note: 'APK, push notifications included. iOS is planned.' },
  } as Record<PlatformId, { name: string; note: string }>,
  allReleases: 'Every release and its changelog',

  serverTitle: 'Your own launch pad.',
  serverLede: 'Vibez is the server every RocketVibe app speaks natively: Rust, Axum and PostgreSQL in one binary, with a web client inside.',
  serverFeatures: [
    ['Encrypted by default', 'MLS end-to-end encryption in the native apps, and in the browser through WebAssembly.'],
    ['Voice', 'A LiveKit SFU carries voice channels, calls in any room and direct calls that ring.'],
    ['Yours to run', 'Invitation codes, administration inside the app, reports, bots with API keys, push and email verification.'],
  ],
  serverSteps: 'Start one',
  comments: ['the code and its configuration', 'set VIBEZ_DATABASE_PASSWORD in it', 'the server and PostgreSQL', 'a first admin, then an invitation'],
  serverNote: 'It listens on 127.0.0.1:3400. In production, put Caddy in front for HTTPS.',
  image: 'Image',
  binary: 'Binary',
  version: 'Version',

  closing: 'Your magical little chat corner ✨',
  launch: 'Launch the rocket',
  honest:
    'A personal project under active development. RocketVibe is not affiliated with Rocket.Chat, Mattermost, Infomaniak, Slack, Microsoft or Meta.',
  footer: 'Made by MarcDown',
};

const fr: typeof en = {
  title: 'RocketVibe : vos discussions, une petite fusée',
  description:
    'Vos comptes Rocket.Chat, Mattermost, kChat et Vibez dans une seule app native, sur Linux, Windows, macOS et Android. Et Vibez, un serveur de chat en Rust avec chiffrement de bout en bout MLS et la voix.',
  switchTitle: 'English version',
  darkMode: 'Mode sombre',
  nav: { lines: 'Réseaux', offline: 'Hors ligne', download: 'Télécharger', server: 'Serveur', source: 'Source' },
  locale: 'fr-FR',

  headline: ['Vos discussions,', 'une petite', 'fusée.'],
  lede: 'Vos comptes Rocket.Chat, Mattermost, kChat et Vibez dans une seule app native, sur Linux, Windows, macOS et Android. Chaque compte reste connecté, même ceux que vous ne regardez pas.',
  downloadFor: 'Télécharger pour',
  download: 'Télécharger',
  otherPlatforms: 'Toutes les plateformes',

  shot: 'RocketVibe sur Linux, connectée à un serveur Rocket.Chat : la liste des salons à gauche, le canal launch-pad ouvert à droite.',
  shotCaption: 'L’app desktop sur Linux, connectée à un serveur Rocket.Chat. Vraie capture.',
  arriving: 'Des messages qui arrivent de quatre réseaux',

  tunnel: {
    beats: [
      ['Lit sans réseau', 'Salons et historique vivent sur votre appareil. L’app s’ouvre et défile sans aucune connexion.'],
      ['Écrit sans réseau aussi', 'Ce que vous envoyez hors ligne attend dans une file, dans l’ordre, chaque message marqué d’une horloge.'],
      ['Rattrape tout seule', 'Quand le réseau revient, la file part d’elle-même et chaque compte récupère ce qu’il a manqué.'],
    ],
    online: 'Connecté',
    offline: 'Pas de réseau',
    waiting: ['1 message en attente', '{n} messages en attente'],
    back: 'De retour, à jour',
    room: '#launch-pad',
    before: [
      { who: 'Hugo', text: 'Le build est vert sur les trois plateformes.' },
      { who: 'Léa', text: 'Le brouillon du changelog est en ligne.' },
    ],
    mine: ['Je monte dans le train, le réseau va couper.', 'Changelog relu dans le tunnel. Deux coquilles, corrigées.', 'Publiez quand vous voulez 🚀'],
    after: [{ who: 'Léa', text: 'Tagué. Bon retour !' }],
    you: 'Vous',
    sent: 'Envoyé',
    queued: 'En attente du réseau',
    label: 'Une conversation qui continue pendant que le réseau tombe',
  },

  lines: {
    rocket: {
      name: 'Rocket.Chat',
      note: 'Rocket.Chat 8 ou plus récent, auto-hébergé, avec fils, réactions, épingles, salons chiffrés et appels Jitsi.',
      room: '#infra',
      chats: [
        { room: '#infra', who: 'Hugo', text: 'Sauvegarde de nuit finie en 4 minutes.' },
        { room: '#infra', who: 'Inès', text: 'Qui a l’astreinte ce week-end ?' },
        { room: '#infra', who: 'Hugo', text: 'Le disque de db-2 est à 81 %, je m’en occupe.' },
        { room: '#infra', who: 'Sam', text: 'Mergé. Merci pour la relecture !' },
      ],
    },
    matter: {
      name: 'Mattermost',
      note: 'Serveurs Mattermost, leurs équipes en sections et les fils que vous suivez dans une seule boîte.',
      room: 'Design',
      chats: [
        { room: 'Design', who: 'Maëlle', text: 'Les nouvelles maquettes sont dans le fil.' },
        { room: 'Design', who: 'Tom', text: 'Le point passe à 10 h 15 aujourd’hui.' },
        { room: 'Design', who: 'Maëlle', text: 'On garde les coins arrondis ?' },
      ],
    },
    vibez: {
      name: 'Vibez',
      note: 'Notre propre serveur. Chaque salon chiffré de bout en bout avec MLS, salons vocaux, appels qui sonnent.',
      room: '#launch-pad',
      chats: [
        { room: '#launch-pad', who: 'Zoé', text: 'La 0.34 est signée et publiée.' },
        { room: '#launch-pad', who: 'Noé', text: 'Salon vocal dans cinq minutes ?' },
        { room: '#launch-pad', who: 'Léa', text: 'J’apporte le changelog.' },
        { room: '#launch-pad', who: 'Zoé', text: 'La mise à jour a refusé mon build raté. Parfait.' },
      ],
    },
    kchat: {
      name: 'kChat',
      note: 'Le Mattermost d’Infomaniak : connexion avec votre compte Infomaniak, et tous ses serveurs d’équipe.',
      room: 'general',
      chats: [
        { room: 'general', who: 'Claire', text: 'Les factures de novembre sont parties.' },
        { room: 'general', who: 'Yann', text: 'Déjeuner à 12 h 30 ?' },
        { room: 'general', who: 'Claire', text: 'Le lien kMeet est épinglé.' },
      ],
    },
  },

  extras: {
    slack: {
      name: 'Slack',
      note: 'Connexion par la page de Slack elle-même. Salons, fils, fichiers, réactions et huddles, en direct.',
      room: '#general',
      chats: [
        { room: '#general', who: 'Ana', text: 'La rétro passe à jeudi.' },
        { room: '#general', who: 'Ben', text: 'Huddle dans cinq minutes ?' },
      ],
    },
    teams: {
      name: 'Microsoft Teams',
      note: 'Connexion par code d’appareil Microsoft. Conversations et canaux avec leurs non-lus, l’historique et les messages en direct.',
      room: 'Marketing',
      chats: [
        { room: 'Marketing', who: 'Chloé', text: 'La présentation est dans les fichiers du canal.' },
        { room: 'Marketing', who: 'Omar', text: 'Validé, merci !' },
      ],
    },
    whatsapp: {
      name: 'WhatsApp',
      note: 'Liée comme un appareil, comme WhatsApp Desktop. Le moteur tourne sur votre machine ; rien ne passe par un serveur Vibez.',
      room: 'Famille',
      chats: [
        { room: 'Famille', who: 'Maman', text: 'Déjeuner dimanche à la maison ?' },
        { room: 'Famille', who: 'Jules', text: 'J’apporte le dessert 🍰' },
      ],
    },
  },
  unlock: {
    title: 'Mode développeur déverrouillé',
    text: 'Slack, Microsoft Teams et WhatsApp sont expérimentaux dans les apps aussi. Pour les y afficher, activez neuf fois de suite la fusée de l’écran de connexion.',
    hide: 'Masquer les réseaux expérimentaux',
    close: 'Fermer',
    tag: 'Expérimental',
    hint: 'Psst... Vous avez déjà joué à Contra ?',
  },

  linesTitle: 'Quatre réseaux, une seule app',
  linesTitleUnlocked: 'Sept réseaux, une seule app',
  linesLede: 'Ajoutez autant de comptes que vous en avez, sur n’importe quel mélange de serveurs. Chacun garde sa connexion, ses notifications et ses appels.',

  featuresTitle: 'Faite pour le jour où le réseau tombe',
  features: [
    ['Tous les comptes restent éveillés', 'Les comptes que vous ne regardez pas gardent leur connexion : leurs messages notifient, leurs appels sonnent.'],
    ['Les fils ont leur boîte', 'Tous les fils que vous suivez dans une liste, avec leur propre compteur.'],
    ['Appels et messages vocaux', 'Appels voix et vidéo, salons vocaux sur Vibez, messages vocaux partout.'],
    ['Plus tard, pas maintenant', 'Messages programmés, rappels, notes, épingles et favoris.'],
    ['Mises à jour signées', 'Le desktop se met à jour seul et refuse toute version dont la signature échoue.'],
    ['Salons chiffrés', 'Les salons chiffrés de bout en bout de Rocket.Chat, fichiers compris, une fois votre clé déverrouillée.'],
  ],

  downloadTitle: 'Installer l’app',
  downloadLede: 'La même app sur chaque appareil. Chacun reçoit les mêmes fonctions, et vos comptes s’y présentent et s’y utilisent de la même façon.',
  released: (d: string) => `Sortie le ${d}`,
  platforms: {
    linux: { name: 'Linux', note: 'L’AppImage nécessite Vulkan ou OpenGL 4 et s’utilise sans installation.' },
    windows: { name: 'Windows', note: 'S’installe pour votre utilisateur, sans droits administrateur.' },
    macos: { name: 'macOS', note: 'Apple Silicon, macOS 15 ou plus récent. Signée et notarisée. SwiftUI ou GPUI, au choix.' },
    android: { name: 'Android', note: 'APK, notifications push comprises. iOS est prévu.' },
  },
  allReleases: 'Toutes les versions et leur changelog',

  serverTitle: 'Votre propre pas de tir.',
  serverLede: 'Vibez est le serveur que toutes les apps RocketVibe parlent nativement : Rust, Axum et PostgreSQL dans un seul binaire, avec un client web dedans.',
  serverFeatures: [
    ['Chiffré par défaut', 'Chiffrement de bout en bout MLS dans les apps natives, et dans le navigateur via WebAssembly.'],
    ['La voix', 'Un SFU LiveKit porte les salons vocaux, les appels dans tout salon et les appels directs qui sonnent.'],
    ['À vous de le gérer', 'Codes d’invitation, administration dans l’app, signalements, bots avec clés d’API, push et vérification d’e-mail.'],
  ],
  serverSteps: 'En lancer un',
  comments: ['le code et sa configuration', 'y définir VIBEZ_DATABASE_PASSWORD', 'le serveur et PostgreSQL', 'un premier admin, puis une invitation'],
  serverNote: 'Il écoute sur 127.0.0.1:3400. En production, placez Caddy devant pour le HTTPS.',
  image: 'Image',
  binary: 'Binaire',
  version: 'Version',

  closing: 'Ton coin de chat magique ✨',
  launch: 'Faire décoller la fusée',
  honest:
    'Un projet personnel en développement actif. RocketVibe n’est affilié ni à Rocket.Chat, ni à Mattermost, ni à Infomaniak, ni à Slack, ni à Microsoft, ni à Meta.',
  footer: 'Fait par MarcDown',
};

export const ui = { en, fr };
