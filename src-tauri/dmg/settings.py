# Look of the disk image, see https://dmgbuild.readthedocs.io. Used by tools/build.sh.
import os.path
import unicodedata

app = defines['app']  # noqa: F821, provided by dmgbuild
here = defines['here']  # noqa: F821
files = [(app, 'Šuplík.app')]
symlinks = {'Aplikace': '/Applications'}
icon = os.path.join(here, '../icons/icon.icns')
background = os.path.join(here, 'background.tiff')
format = 'ULFO'
filesystem = 'HFS+'
window_rect = ((240, 180), (660, 468))  # the title bar takes 28 of the height
default_view = 'icon-view'
show_toolbar = show_status_bar = show_tab_view = show_pathbar = show_sidebar = False
icon_size = 128
text_size = 14
icon_locations = {'Šuplík.app': (180, 212), 'Aplikace': (480, 212)}
# People who show hidden files would see these over the picture.
icon_locations.update({name: (180, 900) for name in ('.background.tiff', '.VolumeIcon.icns', '.DS_Store', '.fseventsd', '.Trashes')})
# HFS+ stores names decomposed, and the layout has to use the same spelling.
icon_locations = {unicodedata.normalize('NFD', name): at for name, at in icon_locations.items()}
