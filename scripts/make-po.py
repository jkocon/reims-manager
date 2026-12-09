#!/usr/bin/env python3
# Writes lang/pl/LC_MESSAGES/reims-manager.po from the @tr() strings in ui/app.slint and the
# Polish table below; run from the repository root. Fails listing any string without Polish.
import re, sys
src = open('ui/app.slint').read()
# Slint's default @tr context is the name of the component the string is in.
pairs = set()
ctx = ""
for line in src.splitlines():
    m = re.match(r'\s*(?:export\s+)?component\s+([\w-]+)', line)
    if m:
        ctx = m.group(1)
    for i in re.findall(r'@tr\("((?:[^"\\]|\\.)*)"', line):
        pairs.add((ctx, i))
pairs = sorted(pairs)
ids = sorted({i for _, i in pairs})
pl = {
 r"1. Choose a language (unless set above).\n2. Disk Utility → View → Show All Devices → pick the VM's disk, the largest \"QEMU NVMe Ctrl Media\" (or \"QEMU HARDDISK Media\"), ≈ the disk size above → Erase as APFS, GUID.\n3. Close Disk Utility → Reinstall macOS → pick that disk. With the offline installer run in Terminal: sh /Volumes/Installer/install-macos.sh\n4. The VM restarts several times. When the macOS desktop is up, press \"Eject installer\" on the VM's page.":
 r'1. Wybierz język (jeśli nie ustawiono powyżej).\n2. Narzędzie dyskowe → Widok → Pokaż wszystkie urządzenia → wybierz dysk maszyny, największy \"QEMU NVMe Ctrl Media\" (albo \"QEMU HARDDISK Media\"), ≈ rozmiar dysku powyżej → Wymaż jako APFS, GUID.\n3. Zamknij Narzędzie dyskowe → Zainstaluj ponownie macOS → wybierz ten dysk. Przy instalatorze offline uruchom w Terminalu: sh /Volumes/Installer/install-macos.sh\n4. Maszyna kilka razy się zrestartuje. Gdy pojawi się pulpit macOS, kliknij \"Wysuń instalator\" na stronie maszyny.',
 'Ask at first boot': 'Zapytaj przy pierwszym starcie',
 'Audio': 'Dźwięk',
 'Borderless (fills the screen)': 'Bez ramki (cały ekran)',
 'broken': 'uszkodzona',
 'Bug report': 'Raport błędu',
 'Cancel': 'Anuluj',
 'Check again': 'Sprawdź ponownie',
 'CPUs': 'Procesory',
 'Create': 'Utwórz',
 'Delete': 'Usuń',
 'Delete {}?': 'Usunąć {}?',
 'Delete…': 'Usuń…',
 'Delete all': 'Usuń wszystkie',
 'Disk: ': 'Dysk: ',
 'Disk (GiB)': 'Dysk (GiB)',
 'Displays': 'Ekrany',
 'Downloaded installers': 'Pobrane instalatory',
 'Eject installer': 'Wysuń instalator',
 'GPU': 'GPU',
 'Host check (reims-ctl doctor)': 'Sprawdzenie systemu (reims-ctl doctor)',
 'Installer': 'Instalator',
 'Installer language': 'Język instalatora',
 'Install reims-vgpu': 'Zainstaluj reims-vgpu',
 'Its disk, with macOS and everything in it, is deleted too, unless you keep the files.': 'Jej dysk, z macOS i całą zawartością, też zostanie usunięty, chyba że zachowasz pliki.',
 'Keep its files on disk': 'Zachowaj pliki na dysku',
 "macOS is downloaded straight from Apple. reims-vgpu's drivers need macOS 26.4 (Tahoe) or later.": 'macOS jest pobierany prosto od Apple. Sterowniki reims-vgpu wymagają macOS 26.4 (Tahoe) lub nowszego.',
 'Memory (GiB)': 'Pamięć (GiB)',
 'Name': 'Nazwa',
 'Network': 'Sieć',
 'New macOS VM': 'Nowa maszyna macOS',
 '＋ New VM': '＋ Nowa maszyna',
 'No VMs yet.': 'Brak maszyn.',
 'off': 'wyłączony',
 'Offline, one release (13–20 GB)': 'Offline, konkretne wydanie (13–20 GB)',
 'Open folder': 'Otwórz folder',
 'paused': 'wstrzymana',
 'Pick a VM on the left, or make a new one.': 'Wybierz maszynę po lewej albo utwórz nową.',
 'Power off': 'Wyłącz zasilanie',
 'Progress': 'Postęp',
 'QEMU log': 'Log QEMU',
 'Recovery, newest Tahoe (≈1 GB)': 'Recovery, najnowsze Tahoe (≈1 GB)',
 'Refresh': 'Odśwież',
 r"Reims Manager runs macOS virtual machines with GPU acceleration, using reims-vgpu (github.com/steelbrain/reims-vgpu). Its tool, reims-ctl, is not installed yet.\n\nThe installer opens in a terminal: it clones reims-vgpu, installs the build's packages with pacman/apt/dnf (it asks for your password), Rust through rustup, and builds the library and QEMU. The first build takes 10–30 minutes.\n\nThe host needs KVM, a Vulkan GPU driver and Linux 7.2 or later.":
 r'Reims Manager uruchamia maszyny wirtualne macOS z akceleracją GPU, korzystając z reims-vgpu (github.com/steelbrain/reims-vgpu). Jego narzędzie, reims-ctl, nie jest jeszcze zainstalowane.\n\nInstalator otworzy się w terminalu: sklonuje reims-vgpu, zainstaluje pakiety do budowania przez pacman/apt/dnf (zapyta o hasło), Rusta przez rustup i zbuduje bibliotekę oraz QEMU. Pierwsza budowa trwa 10–30 minut.\n\nSystem potrzebuje KVM, sterownika Vulkan dla GPU i jądra Linux 7.2 lub nowszego.',
 'Release': 'Wydanie',
 'Resolution': 'Rozdzielczość',
 'Resume': 'Wznów',
 'Revert': 'Cofnij',
 'running': 'działa',
 'running (headless)': 'działa (bez okna)',
 'Save': 'Zapisz',
 'Settings (apply at next start)': 'Ustawienia (od następnego startu)',
 '■ Shut down': '■ Wyłącz',
 'SSH port': 'Port SSH',
 '▶ Start': '▶ Uruchom',
 'Start headless': 'Uruchom bez okna',
 'Start when ready': 'Uruchom po utworzeniu',
 'stopped': 'zatrzymana',
 '⚙ System': '⚙ System',
 'System': 'System',
 r"The macOS installer is attached. First start: in Recovery open Disk Utility, erase the VM's disk (the largest \"QEMU NVMe Ctrl Media\") as APFS, then choose Reinstall macOS. When macOS is installed, eject the installer.":
 r'Instalator macOS jest podłączony. Pierwszy start: w Recovery otwórz Narzędzie dyskowe, wymaż dysk maszyny (największy \"QEMU NVMe Ctrl Media\") jako APFS, potem wybierz Zainstaluj ponownie macOS. Po instalacji macOS wysuń instalator.',
 'Then, in the VM window': 'Potem, w oknie maszyny',
 'Update reims-vgpu': 'Aktualizuj reims-vgpu',
 'Virtual machines': 'Maszyny wirtualne',
 'VM': 'Maszyna',
 'Welcome': 'Witaj',
}

pl.update({
 '13–20 GB up front; installs without the network.': '13–20 GB od razu; instaluje się bez sieci.',
 'About 1 GB now; macOS downloads the rest as it installs.': 'Teraz ok. 1 GB; resztę macOS pobierze podczas instalacji.',
 'Attached: the VM boots macOS Recovery': 'Podłączony: maszyna startuje do macOS Recovery',
 'Borderless': 'Bez ramki',
 'Broken': 'Uszkodzona',
 "Changes apply at the VM's next start.": 'Zmiany zadziałają przy następnym starcie maszyny.',
 'Changes apply when the VM starts.': 'Zmiany zadziałają przy starcie maszyny.',
 'Checks': 'Testy',
 'Connection': 'Połączenie',
 'Creating…': 'Tworzenie…',
 'Details': 'Szczegóły',
 'Disk': 'Dysk',
 'Eject': 'Wysuń',
 'Enable': 'Włącz',
 'Folder': 'Folder',
 'Free': 'Wolne',
 'Free space': 'Wolne miejsce',
 'Graphics': 'Grafika',
 'Host': 'Komputer',
 'Installers': 'Instalatory',
 'Memory': 'Pamięć',
 'Missing': 'Brak',
 'New VM': 'Nowa maszyna',
 'None: the VM boots macOS from its disk': 'Brak: maszyna startuje macOS ze swojego dysku',
 'Nothing downloaded.': 'Nic nie pobrano.',
 'Off': 'Wyłączone',
 'Off — turn on Remote Login in macOS too': 'Wyłączone — włącz też Logowanie zdalne w macOS',
 'Offline — one release': 'Offline — konkretne wydanie',
 'On': 'Włączone',
 'Open': 'Otwórz',
 'Paused': 'Wstrzymana',
 'Processor': 'Procesor',
 'RAM': 'RAM',
 'Ready': 'Gotowe',
 'Recovery — newest Tahoe': 'Recovery — najnowsze Tahoe',
 'Running': 'Działa',
 'Running (headless)': 'Działa (bez okna)',
 'Settings of {}': 'Ustawienia: {}',
 'Settings…': 'Ustawienia…',
 'Shared (NAT)': 'Współdzielona (NAT)',
 'Shut down': 'Wyłącz',
 'Start': 'Uruchom',
 'Stopped': 'Zatrzymana',
 'Storage': 'Dysk',
 'Technical info': 'Informacje techniczne',
 'Terminal': 'Terminal',
 'cores': 'rdzeni',
 'free': 'wolne',
 'macOS downloads kept for your next VM. Delete one to get its space back; a later VM downloads it again.': 'Pobrane instalatory macOS, trzymane dla kolejnych maszyn. Usuń, żeby odzyskać miejsce; nowa maszyna pobierze je ponownie.',
 'of': 'z',
 'threads': 'wątków',
})

pl.update({
 'Active now': 'Aktywna teraz',
 '{} has shut down': '{} została wyłączona',
 'Virtual machine {}': 'Maszyna wirtualna {}',
 'Choose the graphics for macOS': 'Wybierz grafikę dla macOS',
 'The computer turns off in {} s — press any key to stay': 'Komputer wyłączy się za {} s — naciśnij dowolny klawisz, żeby zostać',
 'Linux desktop (KDE)': 'Pulpit Linuxa (KDE)',
 'Turn off': 'Wyłącz komputer',
 'Number keys choose, Enter takes the highlighted one.': 'Klawisze z numerami wybierają, Enter wybiera podświetloną kartę.',
})

pl.update({
 "A device given to the VM is macOS's while it runs and comes back when it stops.": 'Urządzenie dane maszynie należy do macOS, póki działa, i wraca po jej zatrzymaniu.',
 'Add': 'Dodaj',
 'Fix': 'Napraw',
 'LAN': 'LAN',
 'Lose changes since?': 'Stracić późniejsze zmiany?',
 'Name, e.g. before the update': 'Nazwa, np. przed aktualizacją',
 'No USB devices.': 'Brak urządzeń USB.',
 'No ports forwarded besides SSH.': 'Poza SSH żadne porty nie są przekierowane.',
 "None yet. A snapshot keeps the VM's disks and settings, so you can go back to them.": 'Jeszcze żadnej. Migawka zachowuje dyski i ustawienia maszyny, żeby można było do nich wrócić.',
 'Plug a display in or out while macOS runs': 'Podłącz lub odłącz monitor, gdy macOS działa',
 'Port forwarding': 'Przekierowanie portów',
 'Restore': 'Przywróć',
 'Shut macOS down to take or restore a snapshot.': 'Wyłącz macOS, żeby zrobić albo przywrócić migawkę.',
 'Snapshots': 'Migawki',
 'Sure?': 'Na pewno?',
 'Take snapshot': 'Zrób migawkę',
 "This user cannot open USB devices yet: reims-ctl's udev rule is missing.": 'Ten użytkownik nie może jeszcze otwierać urządzeń USB: brakuje reguły udev reims-ctl.',
 'USB devices': 'Urządzenia USB',
 'from the LAN too': 'także z sieci LAN',
 'host port': 'port komputera',
 'macOS': 'macOS',
 'macOS port': 'port macOS',
})

pl.update({
 "A whole disk is macOS's while the VM runs, as a SATA disk; a disk this computer uses cannot be given.": 'Cały dysk należy do macOS, póki maszyna działa (jako dysk SATA); dysku używanego przez ten komputer nie da się przekazać.',
 'Advanced': 'Zaawansowane',
 'Audio output': 'Wyjście dźwięku',
 'Change the disk controller only with the installer ejected. 0 s stop timeout: wait for macOS as long as it takes.': 'Kontroler dysku zmieniaj tylko z wysuniętym instalatorem. Limit 0 s: czekaj na wyłączenie macOS bez końca.',
 'Choose…': 'Wybierz…',
 'Disk controller': 'Kontroler dysku',
 'Give to macOS': 'Daj macOS',
 'MAC address': 'Adres MAC',
 'No other disks.': 'Brak innych dysków.',
 'QEMU arguments': 'Argumenty QEMU',
 'Rebuild OpenCore': 'Przebuduj OpenCore',
 'Refresh rate': 'Odświeżanie',
 'Replace…': 'Zmień…',
 'Stop timeout (s)': 'Limit wyłączania (s)',
 'Take back': 'Zabierz',
 'Used by this computer': 'Używany przez ten komputer',
 'Whole disks': 'Całe dyski',
 'auto': 'auto',
 "auto (the screen's)": 'auto (jak ekran)',
 'macOS may erase it. Sure?': 'macOS może go wymazać. Na pewno?',
 'none': 'brak',
})

missing = [i for i in ids if i not in pl]
if missing:
    print("MISSING:", missing); sys.exit(1)
out = ['msgid ""', 'msgstr ""', '"Content-Type: text/plain; charset=UTF-8\\n"', '"Language: pl\\n"', '"Plural-Forms: nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);\\n"', '']
for c, i in pairs:
    out += [f'msgctxt "{c}"', f'msgid "{i}"', f'msgstr "{pl[i]}"', '']
open('lang/pl/LC_MESSAGES/reims-manager.po', 'w').write('\n'.join(out))
print(len(ids), "strings")
