# A window whose content keeps changing (a moving ball and a running clock),
# standing in for a video or a meeting in the draw scenario.
import math
import time

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gtk


def draw(_area, cr, width, height):
    t = time.monotonic()
    cr.set_source_rgb(0.12, 0.16, 0.22)
    cr.paint()
    cr.set_source_rgb(0.26, 0.78, 0.72)
    cr.arc(width / 2 + math.cos(t * 2) * width / 3, height / 2 + math.sin(t * 3) * height / 4,
           40, 0, 2 * math.pi)
    cr.fill()
    cr.set_source_rgb(1, 1, 1)
    cr.select_font_face('Sans')
    cr.set_font_size(48)
    cr.move_to(40, 80)
    cr.show_text(time.strftime('LIVE %H:%M:%S'))


def activate(app):
    win = Gtk.ApplicationWindow(application=app, title='Live test',
                                default_width=900, default_height=560)
    area = Gtk.DrawingArea()
    area.set_draw_func(draw)
    area.add_tick_callback(lambda widget, _clock: widget.queue_draw() or True)
    win.set_child(area)
    win.present()


app = Gtk.Application(application_id='dev.kairo.LiveTest')
app.connect('activate', activate)
app.run()
