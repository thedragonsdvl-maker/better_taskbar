// The interface is written in Romanian; this maps every string to English.
// To add a language: copy EN, translate the values and add it to LANGS
// (and to `lang` in src/prefs.rs and the language pickers in settings.html / setup.html).
const EN = {
  // bar
  'Ferestre deschise': 'Open windows', 'Desktop': 'Desktop', 'Înapoi': 'Back', 'Căutare': 'Search', 'Aplicații': 'Apps',
  'Iconițe ascunse': 'Hidden icons', 'Setări rapide (rotița schimbă volumul)': 'Quick settings (scroll to change the volume)',
  'Notificări și calendar': 'Notifications and calendar',
  // drawer
  'Jocuri': 'Games', 'Creativ': 'Creative', 'Birou': 'Office', 'Programare': 'Development', 'Dispozitive': 'Devices',
  'Utilitare': 'Utilities', 'Sistem': 'System', 'Altele': 'Other',
  'Caută': 'Search', 'Caută aplicații': 'Search apps', 'Nicio aplicație găsită': 'No apps found',
  'Arată foldere pe categorii': 'Show category folders', 'Arată toate aplicațiile, de la A la Z': 'Show all apps, A to Z',
  // search
  'Ce cauți?': 'What are you looking for?', 'Aplicații sugerate': 'Suggested apps', 'Setări': 'Settings', 'Căutări recente': 'Recent searches',
  'Șterge tot': 'Clear all', 'Caută „{}” pe internet': 'Search the web for “{}”', 'Caută „{}” în fișiere': 'Search files for “{}”',
  'Ecran': 'Display', 'Sunet': 'Sound', 'Baterie': 'Battery', 'Actualizări Windows': 'Windows Update', 'Lumină de noapte': 'Night light',
  'Fundal': 'Background', 'Culori': 'Colors', 'Aplicații instalate': 'Installed apps', 'Stocare': 'Storage', 'Confidențialitate': 'Privacy',
  'Tastatură': 'Keyboard', 'Data și ora': 'Date and time', 'Imprimante': 'Printers', 'Despre PC': 'About this PC',
  // quick settings
  'Pornește sau oprește Wi-Fi': 'Turn Wi-Fi on or off', 'Alege rețeaua': 'Choose a network', 'Pornește sau oprește Bluetooth': 'Turn Bluetooth on or off',
  'Dispozitive Bluetooth': 'Bluetooth devices', 'Mod avion': 'Flight mode', 'Noapte': 'Night light', 'Accesibilitate': 'Accessibility',
  'Subtitrări': 'Captions', 'Luminozitatea ecranului laptopului': 'Laptop screen brightness', 'Volum': 'Volume', 'Fără sunet': 'Mute',
  'Setări de sunet': 'Sound settings', 'Setări Windows': 'Windows settings', 'La priză': 'Plugged in', 'Pe baterie': 'On battery',
  'Indisponibil': 'Unavailable', 'Oprit': 'Off', 'Pornit': 'On', 'Personalizează BlurDesk': 'Customize BlurDesk',
  // window previews
  'Închide fereastra': 'Close window',
  // settings
  'Aspect': 'Look', 'Bară': 'Bar', 'Ferestre și animații': 'Windows and motion', 'Sertar și căutare': 'Drawer and search', 'Scurtături': 'Shortcuts',
  'General': 'General', 'Temă': 'Theme', 'Culoarea sticlei': 'Glass color', 'Culoarea de accent': 'Accent color',
  'Butoane pornite și aplicația activă': 'Active buttons and the active app', 'Cât de închisă e sticla': 'Glass darkness', 'Blur': 'Blur',
  'Cât de vii sunt culorile din spate': 'How vivid the colors behind are', 'Colțurile panourilor': 'Panel corners', 'Forma iconițelor': 'Icon shape',
  'Rotunjită': 'Rounded', 'Cerc': 'Circle', 'Pătrată': 'Square', 'Moale': 'Soft',
  'Grafit': 'Graphite', 'Ocean': 'Ocean', 'Pădure': 'Forest', 'Violet': 'Violet', 'Apus': 'Sunset', 'Roz': 'Pink', 'Clar': 'Clear', 'Miez de noapte': 'Midnight',
  'Poziția iconițelor': 'Icon position', 'Centru': 'Center', 'Stânga': 'Left', 'Mărimea iconițelor': 'Icon size',
  'Bară pe toate ecranele': 'Bar on all displays', 'Altfel doar pe ecranul principal': 'Otherwise only on the primary one',
  'Butoanele de navigare': 'Navigation buttons', 'Ferestre deschise, desktop și înapoi': 'Open windows, desktop and back', 'Butonul de căutare': 'Search button',
  'Butonul pentru iconițe ascunse': 'Hidden icons button', 'Data sub ceas': 'Date under the clock', 'Secunde la ceas': 'Seconds on the clock', 'Ceas de 24 de ore': '24-hour clock',
  'Previzualizarea ferestrelor': 'Window previews', 'Toate ferestrele unei aplicații, cu imagine live': 'All windows of an app, with live images',
  'La hover': 'On hover', 'Apăsare lungă': 'Long press', 'Oprită': 'Off', 'Întârziere la hover': 'Hover delay',
  'Minimizată': 'Minimized', 'Ecranul': 'Display', 'Ferestrele ies din iconiță': 'Windows fly out of their icon', 'Și intră înapoi când le minimizezi': 'And back into it when minimized',
  'Animații': 'Animations', 'Viteza animațiilor': 'Animation speed', 'Mărimea sertarului': 'Drawer size', 'Iconițe pe rând': 'Icons per row', 'Motor de căutare': 'Search engine',
  'Pe bară': 'On the bar', 'Pe desktop': 'On the desktop', 'Trage ca să schimbi ordinea, click ca să scoți.': 'Drag to reorder, click to remove.',
  'Adaugă aplicații': 'Add apps', 'Caută o aplicație': 'Find an app', 'Lista e plină': 'The list is full', 'Nimic aici încă': 'Nothing here yet',
  'Deschide aplicațiile': 'Open the app drawer', 'Deschide căutarea': 'Open search', 'Apasă tastele…': 'Press the keys…', 'Fără scurtătură': 'No shortcut',
  'Ocupată de altă aplicație': 'Already used by another app', 'Click pe scurtătură, apoi apasă combinația nouă. Esc renunță, Backspace o șterge.': 'Click a shortcut, then press the new keys. Esc cancels, Backspace clears it.',
  'Limba': 'Language', 'Pornește odată cu Windows': 'Start with Windows', 'Iconițe pe desktop': 'Desktop icons', 'Rândul de aplicații de deasupra barei': 'The row of apps above the bar',
  'Configurarea inițială': 'Welcome setup', 'Pornește din nou pașii de la început': 'Go through the first steps again', 'Deschide': 'Open',
  'Fișierele BlurDesk': 'BlurDesk files', 'Setările și jurnalul de erori': 'Settings and error log', 'Setările implicite': 'Default settings',
  'Aplicațiile alese rămân': 'Your chosen apps are kept', 'Resetează': 'Reset', 'Sigur?': 'Sure?', 'Închide BlurDesk': 'Exit BlurDesk', 'Revine bara Windows': 'The Windows taskbar comes back',
  'Ieșire': 'Exit', 'Versiunea': 'Version', 'open source, licență MIT': 'open source, MIT license', 'Închide': 'Close',
  // setup
  'Bine ai venit': 'Welcome', 'O bară și un sertar de aplicații din sticlă, cu animații fluide, pentru Windows.': 'A glass taskbar and app drawer for Windows, with fluid motion.',
  'Bara Windows e doar ascunsă. Revine imediat ce închizi BlurDesk.': 'The Windows taskbar is only hidden. It comes back as soon as you exit BlurDesk.',
  'Alege aspectul': 'Pick a look', 'Vezi schimbarea imediat, pe bară și aici.': 'Changes show right away, on the bar and here.',
  'Alege aplicațiile de pe bară': 'Choose the apps on the bar', 'Click pe o aplicație ca să o pui sau să o scoți.': 'Click an app to add or remove it.', 'Se caută aplicațiile…': 'Looking for your apps…',
  'Cum vrei să meargă': 'How it should work', 'Gata!': 'All set!', 'Câteva lucruri bune de știut:': 'A few things worth knowing:',
  'deschide aplicațiile': 'opens the app drawer', 'deschide căutarea': 'opens search', 'Click dreapta': 'Right click', 'pe bară: personalizare și ieșire': 'on the bar: customize or exit',
  'Rotița': 'Scroll', 'peste iconița de volum schimbă volumul': 'over the volume icon to change the volume',
  'Mai departe': 'Next', 'Sari peste': 'Skip', 'Începe': 'Start',
};
const LANGS = { en: EN };
