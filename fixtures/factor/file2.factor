! Evening round
USING: accessors combinators kernel locals math math.order sequences ;
IN: greenhouse.evening

TUPLE: reading sensor celsius humidity ;

: too-warm? ( reading -- ? ) celsius>> 31 > ;
: too-dry? ( reading -- ? ) humidity>> 40 < ;

: advice ( reading -- str )
    {
        { [ dup too-warm? ] [ drop "open the vents" ] }
        { [ dup too-dry? ] [ drop "run the misters" ] }
        [ drop "nothing to do" ]
    } cond ;

: average-celsius ( readings -- n )
    [ [ celsius>> ] map-sum ] [ length 1 max ] bi / ;
