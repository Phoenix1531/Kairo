# Five colourful GTK 4 windows, one per closing effect, for the closing
# scenario. Titled "Close <n>" so the driver can find them. With "notch", one
# window posing as the Notch's panel instead (Kairo's app id and its title),
# which must close without the effect.
import sys

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, Gtk

CSS = b'''
window.closing { background: linear-gradient(135deg, #5B9DF5, #A78BFA 55%, #F0506E); }
label.big { font-size: 34px; font-weight: 800; color: white; }
label.small { font-size: 16px; color: rgba(255,255,255,0.85); }
'''


def activate(app):
    provider = Gtk.CssProvider()
    provider.load_from_data(CSS)
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    notch = sys.argv[1:] == ['notch']
    for n in range(1 if notch else 5):
        # Small, so the client-side shadow is a wide margin around each.
        win = Gtk.ApplicationWindow(application=app, title='Kairo Notch' if notch else f'Close {n}',
                                    default_width=360, default_height=240)
        win.add_css_class('closing')
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10, valign=Gtk.Align.CENTER)
        box.append(Gtk.Label(label='Kairo', css_classes=['big']))
        box.append(Gtk.Label(label=f'Closing window {n} · lorem ipsum dolor sit amet', css_classes=['small']))
        win.set_child(box)
        win.present()


app = Gtk.Application(application_id='dev.kairo.Kairo' if sys.argv[1:] == ['notch'] else 'dev.kairo.ClosingTest')
app.connect('activate', activate)
app.run([sys.argv[0]])
