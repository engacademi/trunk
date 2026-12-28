Trunk for Linux: the app (bin/trunk-gui) and the command line (bin/trunk)

Both run from here. To have them in your menu and in every terminal, for you alone and without administrator rights:

    cp -r bin share ~/.local/

Open a new terminal, then sign in once:

    trunk auth login

To remove them again, delete these files from ~/.local. Your projects stay where they are.

More: https://www.engacademi.org/trunk
The software that Trunk contains, and its licences: share/doc/trunk/LICENSES.txt
