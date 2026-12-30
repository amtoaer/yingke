wait_match "stream unavailable session=1 ep=$ERROR_EPISODE " 28
sleep 1
snap "business-error-$ERROR_EPISODE"
if grep -q 'player open' "$log";then exit 1;fi
