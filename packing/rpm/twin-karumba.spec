# RPM package for Fedora, OpenMandriva, openSUSE and others.
#
# The game is one executable with everything built in, so one RPM fits them all
# when it's built on a distribution with an older glibc (the GitHub build uses
# AlmaLinux 9). To build it yourself, in the project folder:
#     version=0.5.3
#     mkdir -p ~/rpmbuild/SOURCES
#     git archive --prefix=twin-karumba-$version/ -o ~/rpmbuild/SOURCES/twin-karumba-$version.tar.gz HEAD
#     rpmbuild -bb packing/rpm/twin-karumba.spec
# The build needs network access: cargo downloads the dependencies.

# cargo strips the program: no debug information to split off
%global debug_package %{nil}
%global _build_id_links none

Name:           twin-karumba
Version:        0.5.3
Release:        1
Summary:        Side-scrolling arcade shooter with a twin-rotor heli gunship
License:        LicenseRef-Twin-Karumba-Beta
URL:            https://github.com/nelg/twin-karumba
Source0:        %{url}/archive/refs/tags/v%{version}/twin-karumba-%{version}.tar.gz
ExclusiveArch:  x86_64

BuildRequires:  cargo
BuildRequires:  rust >= 1.85
BuildRequires:  gcc
BuildRequires:  desktop-file-utils

# opened at run time, so rpmbuild can't find them by itself (named by library,
# because the package names differ between distributions)
Requires:       libX11.so.6()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libGL.so.1()(64bit)
Requires:       hicolor-icon-theme
# sound: PulseAudio or PipeWire, else ALSA
Recommends:     libpulse-simple.so.0()(64bit)
Recommends:     libasound.so.2()(64bit)

%description
Fly the KX-2, a twin-rotor heli gunship, through a forced side-scroller in the
style of the arcade classics: guns, bombs, a laser and a crane, caves, cities
and Mars, for 1 or 2 players on one computer.

%prep
%autosetup

%build
cargo build --locked --release --features embed

%install
CARGO_TARGET_DIR=target sh packing/linux/install.sh %{buildroot}
desktop-file-validate %{buildroot}%{_datadir}/applications/twin-karumba.desktop

%files
%license LICENSE AUTHORS
%{_bindir}/twin-karumba
%{_datadir}/applications/twin-karumba.desktop
%{_datadir}/icons/hicolor/*/apps/twin-karumba.png

%changelog
* Mon Dec 28 2026 Glen Ogilvie <nelg@users.noreply.github.com> - 0.5.3-1
- Levels with skipped stages don't count for the hall of fame

* Sun Dec 27 2026 Glen Ogilvie <nelg@users.noreply.github.com> - 0.5.2-1
- Level codes are different on every device

* Sat Dec 26 2026 Glen Ogilvie <nelg@users.noreply.github.com> - 0.5.1-1
- Watch runs from the hall of fame in the game

* Wed Dec 23 2026 Glen Ogilvie <nelg@users.noreply.github.com> - 0.5.0-1
- level 5, winner screen

* Tue Dec 22 2026 Glen Ogilvie <nelg@users.noreply.github.com> - 0.4.0-1
- first RPM package
