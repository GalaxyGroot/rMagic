# Technologies

Options > Tech Manager lists every Magic technology file (`.tech`) in the folders here, besides
the built-in ones in `../sys`. To add your own, make a folder for it here and put the file in.

| Folder | Technology | Process | Lambda |
|---|---|---|---|
| `scn3me_subm` | `SCN3ME_SUBM.30`: MOSIS scalable CMOS, 3 metals, 2 polys | AMI C5 | 0.30 um |
| `scn4m_subm` | `SCN4M_SUBM.20`: MOSIS scalable CMOS, 4 metals | TSMC 0.35 um | 0.20 um |

These two files are not under rMagic's MIT licence. They are from qflow by Tim Edwards
(Open Circuit Design), "GPL Copyright (c) 2017", as distributed with OpenRAM
(https://github.com/VLSIDA/OpenRAM, `technology/`), unchanged except for line endings. The GPL is
in `LICENSE` in each folder. rMagic only reads them, as it reads any technology file.
