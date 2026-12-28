CARGO ?= $(if $(wildcard $(HOME)/.cargo/bin/cargo),$(HOME)/.cargo/bin/cargo,cargo)
CODE ?= code
.PHONY: all test widgets code-test code-load code-editor-load code-stall code-suggest firefox firefox-bar office webkit stress dictionary integration browser browser-startup browser-repeat browser-suggest browser-plain typing-test wayland kwin sway sway-stall slow-firefox sway-browser gnome portal compositors latency direct check bench install rollback uninstall vscode vscode-remove
all:
	$(CARGO) build --offline --locked --workspace --release
test:
	$(CARGO) test --offline --locked --workspace
stress:
	$(CARGO) test --offline --locked --release --test stress
dictionary:
	$(CARGO) test --offline --locked --release --test telex word_boundaries -- --ignored --nocapture
widgets: all
	bash tests/widgets/run.sh "$(CURDIR)/target/release/nboard"
integration:
	$(CARGO) build --offline --locked --workspace
	$(CARGO) test --offline --locked --features gui-tests --test gui
direct:
	$(CARGO) build --offline --locked --workspace
	$(CARGO) test --offline --locked --features gui-tests --test direct
webkit:
	$(CARGO) build --offline --locked --workspace
	$(CARGO) test --offline --locked --features webkit-tests --test webkit
code-test:
	NBOARD_TEST_CODE=1 $(MAKE) integration
code-load:
	NBOARD_TEST_CODE_LOAD=1 $(MAKE) integration
code-editor-load:
	NBOARD_TEST_CODE_EDITOR=1 $(MAKE) code-test
code-stall:
	NBOARD_TEST_CODE_STALL=1 $(MAKE) code-test
code-suggest:
	NBOARD_TEST_CODE_SUGGEST=1 $(MAKE) code-test
firefox:
	NBOARD_TEST_FIREFOX=1 $(MAKE) integration
firefox-bar:
	NBOARD_TEST_FIREFOX_BAR=1 $(MAKE) firefox
office:
	NBOARD_TEST_OFFICE=1 $(MAKE) integration
browser:
	NBOARD_TEST_CHROMIUM=1 $(MAKE) integration
browser-startup:
	NBOARD_TEST_STARTUP=1 $(MAKE) browser
browser-repeat:
	NBOARD_TEST_STARTUP=twice $(MAKE) browser
browser-suggest:
	NBOARD_TEST_SUGGEST=1 $(MAKE) browser
browser-plain:
	NBOARD_TEST_PLAIN=1 $(MAKE) browser
typing-test:
	NBOARD_TEST_TYPING=1 $(MAKE) browser
wayland:
	NBOARD_TEST_WAYLAND=1 $(MAKE) integration
kwin:
	NBOARD_TEST_KWIN=1 $(MAKE) wayland
sway:
	NBOARD_TEST_SWAY=1 $(MAKE) integration
sway-stall:
	NBOARD_TEST_SWAY_STALL=1 $(MAKE) sway
slow-firefox:
	NBOARD_TEST_SLOW_FIREFOX=1 $(MAKE) sway
	NBOARD_TEST_SLOW_FIREFOX=1 $(MAKE) kwin
	NBOARD_TEST_SLOW_FIREFOX=1 $(MAKE) gnome
sway-browser:
	NBOARD_TEST_SWAY_BROWSER=1 $(MAKE) sway
gnome:
	NBOARD_TEST_GNOME=1 $(MAKE) integration
portal:
	NBOARD_TEST_PORTAL=1 $(MAKE) integration
compositors:
	$(CARGO) build --offline --locked --workspace
	$(CARGO) test --offline --locked --features gui-tests --test compositors
latency:
	NBOARD_TEST_LATENCY=1 $(MAKE) browser
	NBOARD_TEST_LATENCY=1 $(MAKE) sway
	NBOARD_TEST_LATENCY=1 $(MAKE) kwin
	NBOARD_TEST_LATENCY=1 $(MAKE) gnome
check:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --all-features --offline --locked -- -D warnings
bench:
	$(CARGO) run --offline --locked --release --example bench
install: all
	./target/release/nboard install
rollback:
	"$(HOME)/.local/bin/nboard" rollback
uninstall:
	"$(HOME)/.local/bin/nboard" uninstall
vscode:
	python3 scripts/vscode.py install --editor "$(CODE)"
vscode-remove:
	python3 scripts/vscode.py remove --editor "$(CODE)"
