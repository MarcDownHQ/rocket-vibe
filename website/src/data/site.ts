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
    { release: 'desktop', ending: '-linux-x86_64.tar.gz', label: 'tar.gz' },
  ],
  windows: [
    { release: 'desktop', ending: '-windows-x86_64-setup.exe', label: 'Installer', labelFr: 'Installeur' },
    { release: 'desktop', ending: '-windows-x86_64.zip', label: 'zip' },
  ],
  macos: [
    { release: 'desktop', ending: '-macos-swiftui-arm64.dmg', label: 'SwiftUI' },
    { release: 'desktop', ending: '-macos-arm64.dmg', label: 'GTK' },
  ],
  android: [{ release: 'mobile', ending: '.apk', label: 'APK' }],
};

export const lineIds = ['vibez', 'rocket', 'matter', 'kchat'] as const;
export type LineId = (typeof lineIds)[number];

export type Chat = { room: string; who: string; text: string };

const en = {
  title: 'Rocket Vibe: every chat, patched through',
  description:
    'Rocket.Chat, Mattermost, kChat and Vibez accounts in one native app for Linux, Windows, macOS and Android. And Vibez, a Rust chat server with MLS end-to-end encryption and voice.',
  switchTitle: 'Version française',
  darkMode: 'Dark mode',
  nav: { lines: 'Networks', offline: 'Offline', download: 'Download', server: 'Server', source: 'Source' },
  locale: 'en-GB',

  headline: ['Every chat,', 'patched through.'],
  lede: 'Your Rocket.Chat, Mattermost, kChat and Vibez accounts in one native app for Linux, Windows, macOS and Android. Every account stays connected, even the ones you are not looking at.',
  downloadFor: 'Download for',
  download: 'Download',
  otherPlatforms: 'All platforms',

  board: {
    hint: 'Each lamp is an account. Pick one to answer it, write something, then pull the network lever.',
    label: 'Switchboard: four accounts patched into one app',
    network: 'Network',
    online: 'Online',
    offline: 'Offline',
    placeholder: 'Message {room}',
    send: 'Send',
    waiting: ['1 message waiting for the network', '{n} messages waiting for the network'] as [string, string],
    caught: 'Caught up',
    you: 'You',
    unread: '{name}, {n} unread',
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
  } as Record<LineId, { name: string; note: string; tag?: string; room: string; chats: Chat[] }>,

  linesTitle: 'Four networks, one app',
  linesLede: 'Add as many accounts as you have, on any mix of servers. Each one keeps its own connection, notifications and calls.',

  featuresTitle: 'Made for the day the network drops',
  features: [
    ['Offline first', 'Rooms and history live on your device. Messages you write offline wait in a queue and leave by themselves.'],
    ['Every account stays awake', 'Accounts you are not looking at keep their connection, so their messages notify and their calls ring.'],
    ['Threads have an inbox', 'Every thread you follow in one list, with its own unread count.'],
    ['Calls and voice notes', 'Voice and video calls, voice channels on Vibez, voice notes everywhere.'],
    ['Later, not now', 'Scheduled messages, reminders, notes, pins and stars.'],
    ['Signed updates', 'The desktop updates itself and refuses any release whose signature fails.'],
  ],

  downloadTitle: 'Get the app',
  downloadLede: 'The same app on every device. Each one gets the same features, and your accounts look and work the same way everywhere.',
  released: (d: string) => `Released ${d}`,
  platforms: {
    linux: { name: 'Linux', note: 'The AppImage runs even where GTK is not installed.' },
    windows: { name: 'Windows', note: 'Installs for your user, no administrator rights.' },
    macos: { name: 'macOS', note: 'Apple Silicon, macOS 15 or later. Signed and notarized. SwiftUI or GTK, your pick.' },
    android: { name: 'Android', note: 'APK, push notifications included. iOS is planned.' },
  } as Record<PlatformId, { name: string; note: string }>,
  allReleases: 'Every release and its changelog',

  serverTitle: 'Run your own exchange.',
  serverLede: 'Vibez is the server every Rocket Vibe app speaks natively: Rust, Axum and PostgreSQL in one binary, with a web client inside.',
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
  honest:
    'A personal project under active development. Rocket Vibe is not affiliated with Rocket.Chat, Mattermost or Infomaniak.',
  footer: 'Made by MarcDown',
};

const fr: typeof en = {
  title: 'Rocket Vibe : toutes vos discussions, en ligne directe',
  description:
    'Vos comptes Rocket.Chat, Mattermost, kChat et Vibez dans une seule app native, sur Linux, Windows, macOS et Android. Et Vibez, un serveur de chat en Rust avec chiffrement de bout en bout MLS et la voix.',
  switchTitle: 'English version',
  darkMode: 'Mode sombre',
  nav: { lines: 'Réseaux', offline: 'Hors ligne', download: 'Télécharger', server: 'Serveur', source: 'Source' },
  locale: 'fr-FR',

  headline: ['Toutes vos discussions,', 'en ligne directe.'],
  lede: 'Vos comptes Rocket.Chat, Mattermost, kChat et Vibez dans une seule app native, sur Linux, Windows, macOS et Android. Chaque compte reste connecté, même ceux que vous ne regardez pas.',
  downloadFor: 'Télécharger pour',
  download: 'Télécharger',
  otherPlatforms: 'Toutes les plateformes',

  board: {
    hint: 'Chaque voyant est un compte. Choisissez-en un pour répondre, écrivez quelque chose, puis abaissez le levier du réseau.',
    label: 'Standard : quatre comptes branchés sur une seule app',
    network: 'Réseau',
    online: 'En ligne',
    offline: 'Hors ligne',
    placeholder: 'Message à {room}',
    send: 'Envoyer',
    waiting: ['1 message attend le réseau', '{n} messages attendent le réseau'],
    caught: 'À jour',
    you: 'Vous',
    unread: '{name}, {n} non lus',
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

  linesTitle: 'Quatre réseaux, une seule app',
  linesLede: 'Ajoutez autant de comptes que vous en avez, sur n’importe quel mélange de serveurs. Chacun garde sa connexion, ses notifications et ses appels.',

  featuresTitle: 'Faite pour le jour où le réseau tombe',
  features: [
    ['Hors ligne d’abord', 'Salons et historique vivent sur votre appareil. Les messages écrits hors ligne attendent dans une file et partent tout seuls.'],
    ['Tous les comptes restent éveillés', 'Les comptes que vous ne regardez pas gardent leur connexion : leurs messages notifient, leurs appels sonnent.'],
    ['Les fils ont leur boîte', 'Tous les fils que vous suivez dans une liste, avec leur propre compteur.'],
    ['Appels et messages vocaux', 'Appels voix et vidéo, salons vocaux sur Vibez, messages vocaux partout.'],
    ['Plus tard, pas maintenant', 'Messages programmés, rappels, notes, épingles et favoris.'],
    ['Mises à jour signées', 'Le desktop se met à jour seul et refuse toute version dont la signature échoue.'],
  ],

  downloadTitle: 'Installer l’app',
  downloadLede: 'La même app sur chaque appareil. Chacun reçoit les mêmes fonctions, et vos comptes s’y présentent et s’y utilisent de la même façon.',
  released: (d: string) => `Sortie le ${d}`,
  platforms: {
    linux: { name: 'Linux', note: 'L’AppImage tourne même sans GTK installé.' },
    windows: { name: 'Windows', note: 'S’installe pour votre utilisateur, sans droits administrateur.' },
    macos: { name: 'macOS', note: 'Apple Silicon, macOS 15 ou plus récent. Signée et notarisée. SwiftUI ou GTK, au choix.' },
    android: { name: 'Android', note: 'APK, notifications push comprises. iOS est prévu.' },
  },
  allReleases: 'Toutes les versions et leur changelog',

  serverTitle: 'Votre propre central.',
  serverLede: 'Vibez est le serveur que toutes les apps Rocket Vibe parlent nativement : Rust, Axum et PostgreSQL dans un seul binaire, avec un client web dedans.',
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
  honest:
    'Un projet personnel en développement actif. Rocket Vibe n’est affilié ni à Rocket.Chat, ni à Mattermost, ni à Infomaniak.',
  footer: 'Fait par MarcDown',
};

export const ui = { en, fr };
