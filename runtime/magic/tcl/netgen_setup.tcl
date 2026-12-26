# SPDX-License-Identifier: MIT
#
# Netgen setup of rMagic's `lvs` for technologies without one of their own (scmos). A PDK
# has its own: lvs <schematic> <setup>, or set NETGEN_SETUP in a .magicrc.

permute default
property default
foreach device {nfet pfet nmos pmos} {
   foreach circuit {1 2} {
      # source and drain are alike; their areas are not in a schematic
      catch {permute "-circuit$circuit $device" 1 3}
      catch {property "-circuit$circuit $device" remove as ad ps pd}
      catch {property "-circuit$circuit $device" tolerance {w 0.01} {l 0.01}}
   }
}
