Name:           obsidian-music-tui
Version:        %{version}
Release:        1
Summary:        Keyboard-driven terminal music player powered by mpv
License:        GPL-3.0-only
URL:            https://github.com/RavaniRoshan/obsidian-music-tui
Source0:        %{name}
Source1:        obsidian-music-tui.desktop
Source2:        obsidian-music-tui.1
Source3:        LICENSE
Source4:        NOTICE.md
BuildArch:      x86_64
Requires:       mpv
Recommends:     yt-dlp
Recommends:     ffmpeg
Recommends:     chafa
Recommends:     libnotify

%description
Obsidian Music TUI is a keyboard-driven terminal music player for Linux and WSL.
It plays local audio files and remote streams through mpv, manages a local
SQLite library, searches YouTube Music via yt-dlp, resolves ranked lossless
sources (Addon/OpenSubsonic/Jellyfin, Monochrome, JioSaavn, YouTube), fetches
synced lyrics from 16 providers, downloads and tags audio with ffmpeg, imports
YouTube/Spotify playlists and Android/Windows JSON v1 backups, exposes a
15-band EQ/DSP chain, MPRIS and desktop notifications.

%prep
# Prebuilt binary is supplied as Source0; nothing to unpack.

%build
# Nothing to build.

%install
mkdir -p %{buildroot}%{_bindir}
install -m 0755 %{SOURCE0} %{buildroot}%{_bindir}/obsidian-music-tui
mkdir -p %{buildroot}%{_datadir}/applications
install -m 0644 %{SOURCE1} %{buildroot}%{_datadir}/applications/obsidian-music-tui.desktop
mkdir -p %{buildroot}%{_mandir}/man1
install -m 0644 %{SOURCE2} %{buildroot}%{_mandir}/man1/obsidian-music-tui.1
mkdir -p %{buildroot}%{_docdir}/%{name}
install -m 0644 %{SOURCE3} %{buildroot}%{_docdir}/%{name}/LICENSE
install -m 0644 %{SOURCE4} %{buildroot}%{_docdir}/%{name}/NOTICE.md

%files
%{_bindir}/obsidian-music-tui
%{_datadir}/applications/obsidian-music-tui.desktop
%{_mandir}/man1/obsidian-music-tui.1
%{_docdir}/%{name}/LICENSE
%{_docdir}/%{name}/NOTICE.md

%changelog
* Sun Dec 27 2026 Ravani Roshan <153442693+RavaniRoshan@users.noreply.github.com> - 1.0.0-1
- Initial M0-M9 release: local library, YouTube search/streams, ranked sources, lyrics, downloads, imports, DSP/EQ, MPRIS, packaging.
