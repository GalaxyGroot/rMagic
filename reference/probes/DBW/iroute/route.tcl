# cell: tut7b
box values 0 0 1 1
iroute route -slabel A -dlabel B
iroute route -dbox
iroute route -drect 0 0 10 10 -dlayers m1
select top cell
iroute route -dselection
