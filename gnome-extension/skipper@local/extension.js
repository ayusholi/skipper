// Which windows are open, where they are and which one is in front, for Skipper.
// App names only: window titles are never read.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const NAME = 'io.github.skipper.Shell';
const PATH = '/io/github/skipper/Shell';
const IFACE = `
<node>
  <interface name="io.github.skipper.Shell">
    <method name="State"><arg type="s" direction="out" name="json"/></method>
    <method name="Activate"><arg type="u" direction="in" name="id"/><arg type="b" direction="out" name="found"/></method>
    <method name="Close"><arg type="u" direction="in" name="id"/><arg type="b" direction="out" name="found"/></method>
    <signal name="Changed"><arg type="s" name="json"/></signal>
  </interface>
</node>`;
// Dragging a window fires many times a second.
const SETTLE_MS = 200;

export default class SkipperEyes extends Extension {
    enable() {
        this._last = '';
        this._windows = new Set();
        this._dbus = Gio.DBusExportedObject.wrapJSObject(IFACE, this);
        this._dbus.export(Gio.DBus.session, PATH);
        this._owner = Gio.DBus.session.own_name(NAME, Gio.BusNameOwnerFlags.NONE, null, null);
        global.display.connectObject(
            'notify::focus-window', () => this._queue(),
            'window-created', (_, w) => this._follow(w), this);
        Shell.WindowTracker.get_default().connectObject(
            'tracked-windows-changed', () => this._queue(), this);
        for (const w of global.display.list_all_windows())
            this._follow(w);
        this._queue();
    }

    // Also runs when the screen locks: nothing is reported from there.
    disable() {
        if (this._timer)
            GLib.source_remove(this._timer);
        this._timer = 0;
        global.display.disconnectObject(this);
        Shell.WindowTracker.get_default().disconnectObject(this);
        for (const w of this._windows)
            w.disconnectObject(this);
        this._windows = null;
        Gio.DBus.session.unown_name(this._owner);
        this._dbus.unexport();
        this._dbus = null;
    }

    _follow(w) {
        if (this._windows.has(w))
            return;
        this._windows.add(w);
        w.connectObject(
            'position-changed', () => this._queue(),
            'size-changed', () => this._queue(),
            'notify::minimized', () => this._queue(),
            'unmanaged', () => {
                w.disconnectObject(this);
                this._windows.delete(w);
                this._queue();
            }, this);
        this._queue();
    }

    _queue() {
        if (this._timer)
            return;
        this._timer = GLib.timeout_add(GLib.PRIORITY_LOW, SETTLE_MS, () => {
            this._timer = 0;
            const json = this.State();
            if (json !== this._last) {
                this._last = json;
                this._dbus.emit_signal('Changed', new GLib.Variant('(s)', [json]));
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    _find(id) {
        return [...this._windows].find(w => w.get_id() === id);
    }

    State() {
        const tracker = Shell.WindowTracker.get_default();
        const windows = [];
        for (const w of this._windows) {
            if (w.get_window_type() !== Meta.WindowType.NORMAL || w.is_skip_taskbar())
                continue;
            const app = tracker.get_window_app(w);
            const r = w.get_frame_rect();
            windows.push({
                id: w.get_id(),
                pid: w.get_pid(),
                class: w.get_wm_class() ?? '',
                name: app?.get_name() ?? '',
                frame: [r.x, r.y, r.width, r.height],
                fullscreen: w.is_fullscreen(),
                minimized: w.minimized,
                closable: w.can_close(),
            });
        }
        windows.sort((a, b) => a.id - b.id);
        return JSON.stringify({
            stage: [global.stage.width, global.stage.height],
            front: global.display.focus_window?.get_id() ?? null,
            windows,
        });
    }

    Activate(id) {
        const w = this._find(id);
        w?.activate(global.get_current_time());
        return !!w;
    }

    // The same as its close button: the app may still ask about unsaved work.
    Close(id) {
        const w = this._find(id);
        w?.delete(global.get_current_time());
        return !!w;
    }
}
