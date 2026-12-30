wait_match 'stream source=catalogue session=1 ep=4 .*refreshed=true' 35
wait_match 'comments session=1 count=18' 20
wait_match 'player tick session=1 ep=4 .*pause=true .*path=Direct' 44
sleep 1.2
click 179 736 431 736
wait_match 'pos=1[0-3]\..*pause=true .*path=Direct' 16
sleep .6
snap business
key i
sleep 1.1
snap business-clock
key i
sleep .75
click 660 768
sleep 1
snap business-quality
