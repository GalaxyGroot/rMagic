# cell: scratch
box values 0 0 10 10
paint m1
label A n m1
box values 20 0 30 10
paint poly
label B s poly
box values 0 0 40 10
select area labels
what -list
select clear
box values 0 0 40 10
paint m2
box values 5 0 25 10
select intersection m1,m2
what -list
