       01  KAYAK-ARCHIVE.
           05  KAYAK-SERIAL        PIC X(12).
           05  KAYAK-LENGTH-CM     PIC 9(4).
           05  KAYAK-SEATS         PIC 9.
           05  KAYAK-HULL          PIC X(10).
           05  KAYAK-LAST-REPAIR.
               10  REPAIR-YEAR     PIC 9(4).
               10  REPAIR-MONTH    PIC 99.
               10  REPAIR-DAY      PIC 99.
           05  KAYAK-STATUS        PIC X.
               88  KAYAK-AVAILABLE VALUE "A".
               88  KAYAK-RENTED    VALUE "R".
               88  KAYAK-BROKEN    VALUE "B".
           05  KAYAK-DAILY-RATE    PIC 9(5)V99.
