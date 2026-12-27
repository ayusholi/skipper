#!/usr/bin/env -S gjs -m
// The control panel in its own window: panel.js <the page's address>. The robot starts it.
// A second start hands its address to the window already open.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=3.0';
import System from 'system';
import WebKit2 from 'gi://WebKit2?version=4.1';

// What GNOME and his screen time call the window, instead of "gjs".
GLib.set_prgname('Skipper panel');
const app = new Gtk.Application({
    application_id: 'io.github.skipper.Panel',
    flags: Gio.ApplicationFlags.HANDLES_COMMAND_LINE,
});
let window, view;

function build(origin) {
    // Nothing on the page is written to disk, its cookie included.
    view = new WebKit2.WebView({web_context: WebKit2.WebContext.new_ephemeral()});
    // Links out of the panel belong in the normal browser.
    view.connect('decide-policy', (_, decision, type) => {
        if (type === WebKit2.PolicyDecisionType.RESPONSE)
            return false;
        const {uri} = decision.get_navigation_action().get_request();
        if (uri.startsWith(origin))
            return false;
        decision.ignore();
        Gio.AppInfo.launch_default_for_uri_async(uri, null, null, null);
        return true;
    });
    window = new Gtk.ApplicationWindow({
        application: app, title: 'Skipper control panel',
        default_width: 1280, default_height: 980,
    });
    window.add(view);
}

app.connect('command-line', (_, line) => {
    const url = line.get_arguments()[1];
    if (!url)
        return 1;
    if (!window)
        build(url.slice(0, url.indexOf('/', 'http://'.length) + 1));
    // Loaded afresh each time: the brain forgets who it let in when it restarts.
    view.load_uri(url);
    // Wayland won't let a window raise itself, but one just put up comes to the front.
    // shortcut: GNOME centres it again, use the add-on's Activate if that ever annoys.
    if (!window.is_active) {
        window.hide();
        window.show_all();
    }
    return 0;
});
System.exit(app.run([System.programInvocationName, ...System.programArgs]));
