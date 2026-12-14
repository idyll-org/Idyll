# gr.sh NAME N SEED BAD : makes and runs, log g10-NAME.log
cd /home/results/audit68; BAD=$4 python3 ${GEN:-gen10.py} $2 $3 $1; N=${N:-8} python3 hh.py "${DIR:-g10}/$1*.idl" -v > g10-$1.log 2>&1; echo finished >> g10-$1.log
