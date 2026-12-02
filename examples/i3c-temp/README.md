NXP P3T17550P I3C example
=========================
This is an example of using I3C transfers with NXP's P3T17550P temperature sensor.
Alternatively it can do I²C transfers if the configuration is not enabling I3C.

Circuit
-------
This example is intended to be used with NXP P3T1755DP-ARD board, TOH devkit and a Qwiic to headers cable.
The colours may vary between different Qwiic to headers cable, this assumes that the wires are black, red, blue and yellow from top to bottom when connected to the devkit.

Connect Qwiic to headers cable between the Qwiic connector on the devkit and headers on the NXP board in the following way:
- Connect the headers side GND (black wire), SDA (blue) and SCL (yellow) to the four pin I3C connector (J13) as indicated by the silkscreen markings under the board.
- Remove the jumper from VDD header (JP1) and connect 3V3 wire (red) to the middle pin.
- Configure SDA and SCL jumpers to use I3C connector.

P | SDA | SCL
--|-----|----
1 | JP  | JP
2 | JP  | JP
3 | NC  | NC

(JP meaning _jumper_ and NC meaning _not connected_.)

Also make sure A0, A1 and A2 jumpers are configured correctly as indicated by this table:

P  | A0 | A1 | A2
---|----|----|----
12 |NCNC|NCNC|JPNC
34 |JPNC|JPNC|JPNC
56 |JPNC|JPNC|NCNC

Note that none of the LEDs light up on the NXP P3T1755DP-ARD board with this wiring.

Memory chip content
-------------------
Example memory chip content has been provided in _memory.yaml_ file.
Build or install _create_toh_bin_ binary and use that to create the data for the chip.
Writing can be done with _toh_writer_ binary.
