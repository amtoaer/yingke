wait_match 'source=Catalogue entries=4 actors=0 more=true' 20
sleep 1.8
snap business-catalog
click 770 530
wait_match 'source=Catalogue entries=2 actors=0 more=false' 18
sleep 1.6
snap business-page2
click 330 191
for i in {1..75}; do if [[ $(grep -c 'source=Catalogue entries=2 actors=0 more=false' "$log") == 2 ]];then break;fi;sleep .2;done
test "$(grep -c 'source=Catalogue entries=2 actors=0 more=false' "$log")" -eq 2
sleep 1.3
snap business-filter
