sleep 2.5
snap linked-entry
click 567 278
wait_match 'session=1 ep=1 .*path=Direct' 36
key n
wait_match 'session=2 ep=2 .*path=Direct' 36
key Right
sleep 1.6
key space
sleep 1.4
snap next-linked
