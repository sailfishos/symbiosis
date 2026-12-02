# SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
#
# SPDX-License-Identifier: BSD-3-Clause

%global rustflags -Clink-arg=-Wl,-z,relro,-z,now

%if ! %{defined _cargo_offline}
%global _cargo_offline %{nil}
%endif

Name:           symbiosis
Version:        0.5.2
Release:        0
Summary:        Sailfish next generation TOHD

License:        BSD-3-Clause
URL:            https://github.com/sailfishos/symbiosis
Source0:        %{name}-%{version}.tar.bz2
Source1:        vendor.tar.zst
Source2:        cargo_config
Source101:      %{name}.service
Source102:      org.sailfishos.tohd1.service
Source103:      %{name}.conf

ExclusiveArch:  aarch64

BuildRequires:  cargo >= 1.75.0
BuildRequires:  rust >= 1.75.0
BuildRequires:  rust-std-static >= 1.75.0
Requires(post): systemd
Requires(postun): systemd

%define userunitdir %{_prefix}/lib/systemd/user
%define systemunitdir %{_prefix}/lib/systemd/system
%define dbussystemservicedir %{_datadir}/dbus-1/system-services
%define dbussystempolicydir %{_datadir}/dbus-1/system.d
%define tohdatadir %{_datadir}/tohd-1

%description
%{summary}.

%package tools
Summary:  Tools for developing TOHs
Provides: toh-tools = %{version}-%{release}

%description tools
%{summary}.

%package examples-blinker
Summary:  Blinker example for %{name}
Requires: %{name} = %{version}-%{release}
Requires(post): systemd

%description examples-blinker
This provides a simple example that enables breathing effect on Inari Blue TOH.

%package examples-i2c-speed-test
Summary:  Speed test example for %{name}
Requires: %{name} = %{version}-%{release}

%description examples-i2c-speed-test
This provides a simple example that tests I²C performance. Make a symlink for
your TOH to enable it.

%package examples-interrupt
Summary:  Interrupt example for %{name}
Requires: %{name} = %{version}-%{release}

%description examples-interrupt
This provides a simple example that demonstrates interrupt pin use.

%package examples-i3c-temp
Summary:  I3C temperature sensor example for %{name}
Requires: %{name} = %{version}-%{release}
Requires(post): systemd

%description examples-i3c-temp
This provides an example of using I3C transfers with a suitable temperature sensor.

%prep
%autosetup -a1 -n %{name}-%{version}

%if 0%{?_obs_build_project:1}
install -D -m 644 %{SOURCE2} .cargo/config
%endif


%build
# When cross-compiling under SB2 rust needs to know what arch to emit
# when nothing is specified on the command line. That usually defaults
# to "whatever rust was built as" but in SB2 rust is accelerated and
# would produce x86 and x86_64 so this is how it knows differently. Not needed
# for native x86 and x86_64 builds
%ifarch %arm
export SB2_RUST_TARGET_TRIPLE=armv7-unknown-linux-gnueabihf
%endif
%ifarch aarch64
export SB2_RUST_TARGET_TRIPLE=aarch64-unknown-linux-gnu
%endif
# This avoids a malloc hang in sb2 gated calls to execvp/dup2/chdir
# during fork/exec. It has no effect outside sb2 so doesn't hurt
# native builds.
%ifnarch %{ix86} x86_64
export SB2_RUST_EXECVP_SHIM="/usr/bin/env LD_PRELOAD=/usr/lib/libsb2/libsb2.so.1 /usr/bin/env"
export SB2_RUST_USE_REAL_EXECVP=Yes
export SB2_RUST_USE_REAL_FN=Yes
%endif

export RUSTFLAGS="%{rustflags}"
export CARGO_HOME=`pwd`/cargo-home/

export CARGO_OFFLINE="%{_cargo_offline}"

# Forcing cargo builds to use a single core in order to make it build more
# reliably. Let's revisit when we upgrade rust. JB#53588
%ifarch %arm aarch64
cargo build -j1 $CARGO_OFFLINE --locked --target $SB2_RUST_TARGET_TRIPLE --release --all-targets
%else
cargo build -j1 $CARGO_OFFLINE --locked --release --all-targets
%endif

%install
%define rustbuilddir target/release
%ifarch %arm
%define rustbuilddir target/armv7-unknown-linux-gnueabihf/release
%endif
%ifarch aarch64
%define rustbuilddir target/aarch64-unknown-linux-gnu/release
%endif

install -d -m0755 %{buildroot}%{tohdatadir}/tohs
install -D -m0755 %{rustbuilddir}/%{name} %{buildroot}%{_bindir}/%{name}
install -D -m0755 %{rustbuilddir}/create_toh_bin %{buildroot}%{_bindir}/create_toh_bin
install -D -m0755 %{rustbuilddir}/toh_reader %{buildroot}%{_sbindir}/toh_reader
install -D -m0755 %{rustbuilddir}/toh_writer %{buildroot}%{_sbindir}/toh_writer

# Systemd unit files and D-Bus configuration
install -D -m0644 %{SOURCE101} %{buildroot}%{systemunitdir}/%{name}.service
install -D -m0644 %{SOURCE102} %{buildroot}%{dbussystemservicedir}/org.sailfishos.tohd1.service
install -D -m0644 %{SOURCE103} %{buildroot}%{dbussystempolicydir}/%{name}.conf

# Packaged symlinks for unit install (alias and enable)
mkdir -p %{buildroot}%{systemunitdir}/multi-user.target.wants
ln -s %{name}.service %{buildroot}%{systemunitdir}/dbus-org.sailfishos.tohd1.service
ln -s ../%{name}.service %{buildroot}%{systemunitdir}/multi-user.target.wants/

# Blinker example
install -D -m0755 %{rustbuilddir}/examples/blinker %{buildroot}%{_libexecdir}/toh/blinker
install -D -m0644 examples/blinker/toh-leds.service %{buildroot}%{userunitdir}/toh-leds.service
install -D -m0644 examples/blinker/blinker.yaml %{buildroot}%{tohdatadir}/examples/blinker.yaml

# Speed test example
install -D -m0755 %{rustbuilddir}/examples/i2c-speed-test %{buildroot}%{_libexecdir}/toh/i2c-speed-test
install -D -m0644 examples/i2c-speed-test/i2c-speed-test.yaml %{buildroot}%{tohdatadir}/examples/i2c-speed-test.yaml

# Interrupt example
install -D -m0755 %{rustbuilddir}/examples/interrupt %{buildroot}%{_libexecdir}/toh/interrupt
install -D -m0644 examples/interrupt/interrupt.yaml %{buildroot}%{tohdatadir}/examples/interrupt.yaml

# I3C temperature sensor example
install -D -m0755 %{rustbuilddir}/examples/i3c-temp %{buildroot}%{_libexecdir}/toh/i3c-temp
install -D -m0644 examples/i3c-temp/p3t17550p.yaml %{buildroot}%{tohdatadir}/tohs/0000/00ff/i3c-temp.yaml

%post
systemctl daemon-reload || :
systemctl try-restart %{name}.service || :

%postun
systemctl daemon-reload || :

%post examples-blinker
systemctl daemon-reload || :

%files
%license LICENSES/BSD-3-Clause.txt
%license LICENSES/THIRD-PARTY.txt
%{_bindir}/%{name}
%dir %{tohdatadir}
%dir %{tohdatadir}/tohs
%{systemunitdir}/%{name}.service
%{systemunitdir}/dbus-org.sailfishos.tohd1.service
%{systemunitdir}/multi-user.target.wants/%{name}.service
%{dbussystemservicedir}/org.sailfishos.tohd1.service
%{dbussystempolicydir}/%{name}.conf

%files tools
%{_bindir}/create_toh_bin
%{_sbindir}/toh_reader
%{_sbindir}/toh_writer

%files examples-blinker
%{_libexecdir}/toh/blinker
%dir %{tohdatadir}/examples
%{tohdatadir}/examples/blinker.yaml
%{userunitdir}/toh-leds.service

%files examples-i2c-speed-test
%{_libexecdir}/toh/i2c-speed-test
%dir %{tohdatadir}/examples
%{tohdatadir}/examples/i2c-speed-test.yaml

%files examples-interrupt
%{_libexecdir}/toh/interrupt
%dir %{tohdatadir}/examples
%{tohdatadir}/examples/interrupt.yaml

%files examples-i3c-temp
%{_libexecdir}/toh/i3c-temp
%{tohdatadir}/tohs/0000
