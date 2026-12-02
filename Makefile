PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
APPDIR ?= $(DATADIR)/applications
ICONDIR ?= $(DATADIR)/icons/hicolor/scalable/apps
STATUSICONDIR ?= $(DATADIR)/icons/hicolor/scalable/status
METAINFODIR ?= $(DATADIR)/metainfo
LOCALEDIR ?= $(DATADIR)/record-screen/locales

APP_ID := io.github.recordscreen.RecordScreen
BINARY := target/release/record-screen

.PHONY: all build test self-test run install uninstall deb clean

all: build

build:
	cargo build --release

test:
	cargo test

self-test:
	cargo run --quiet -- --self-test

run: build
	./$(BINARY)

deb: build
	cargo deb

install:
	@test -x $(BINARY) || { echo "error: $(BINARY) not found; run 'make build' first" >&2; exit 1; }
	install -Dm755 $(BINARY) $(DESTDIR)$(BINDIR)/record-screen
	install -Dm644 data/$(APP_ID).desktop $(DESTDIR)$(APPDIR)/$(APP_ID).desktop
	install -Dm644 data/$(APP_ID).metainfo.xml $(DESTDIR)$(METAINFODIR)/$(APP_ID).metainfo.xml
	install -Dm644 assets/icons/scalable/apps/$(APP_ID).svg $(DESTDIR)$(ICONDIR)/$(APP_ID).svg
	install -Dm644 assets/icons/scalable/status/record-screen-tray.svg $(DESTDIR)$(STATUSICONDIR)/record-screen-tray.svg
	install -Dm644 locales/en.toml $(DESTDIR)$(LOCALEDIR)/en.toml
	install -Dm644 locales/ru.toml $(DESTDIR)$(LOCALEDIR)/ru.toml
	install -Dm644 locales/zh_CN.toml $(DESTDIR)$(LOCALEDIR)/zh_CN.toml
	install -Dm644 locales/es_ES.toml $(DESTDIR)$(LOCALEDIR)/es_ES.toml
	install -Dm644 locales/fr_FR.toml $(DESTDIR)$(LOCALEDIR)/fr_FR.toml
	install -Dm644 locales/de_DE.toml $(DESTDIR)$(LOCALEDIR)/de_DE.toml
	-gtk-update-icon-cache -qtf $(DESTDIR)$(DATADIR)/icons/hicolor 2>/dev/null || true
	-update-desktop-database $(DESTDIR)$(APPDIR) 2>/dev/null || true
	-appstreamcli refresh-cache --force 2>/dev/null || true

uninstall:
	rm -f $(DESTDIR)$(BINDIR)/record-screen
	rm -f $(DESTDIR)$(APPDIR)/$(APP_ID).desktop
	rm -f $(DESTDIR)$(METAINFODIR)/$(APP_ID).metainfo.xml
	rm -f $(DESTDIR)$(ICONDIR)/$(APP_ID).svg
	rm -f $(DESTDIR)$(STATUSICONDIR)/record-screen-tray.svg
	rm -rf $(DESTDIR)$(LOCALEDIR)

clean:
	cargo clean
