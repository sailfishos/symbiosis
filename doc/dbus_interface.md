org.sailfishos.tohd1
====================
Symbiosis provides `org.sailfishos.tohd1` bus name on _system bus_.

TOH info
--------
The D-Bus service provides _TOH info_ on path _/org/sailfishos/tohd1/toh_ via `org.sailfishos.tohd1.Toh` interface's properties.
The content there is a combination of known keys in _TOH payload data_ and _overrides_ from [configuration](configuration.md#override).

Note that TOH info is not always available.
It becomes available when TOH is attached, detected and possible configuration is read successfully.
To follow attaching and detaching of TOH, use the standard `org.freedesktop.DBus.ObjectManager.InterfacesAdded` and `org.freedesktop.DBus.ObjectManager.InterfacesRemoved` signals as defined in [D-Bus specification](https://dbus.freedesktop.org/doc/dbus-specification.html#standard-interfaces-objectmanager).

The properties are as in the following table:
| Property          | Description                                                                           |
|-------------------|---------------------------------------------------------------------------------------|
| `VendorId`        | Vendor ID from TOH header.                                                            |
| `ProductId`       | Product ID from TOH header.                                                           |
| `SerialNumber`    | Serial number from TOH payload.                                                       |
| `VendorName`      | Vendor name from TOH payload or config overrides.                                     |
| `ProductName`     | Product name from TOH payload or config overrides.                                    |
| `VendorWebsite`   | Vendor website from TOH payload or config overrides.                                  |
| `ProductWebsite`  | Product website from TOH payload or config overrides.                                 |
| `LeavePowerOn`    | Request to leave power on after reading payload from TOH payload or config overrides. |
| `PowerInputToh`   | Whether TOH provides power from TOH payload or config overrides.                      |
| `FirmwareVersion` | Freeform firmware version text from TOH payload.                                      |
| `Revision`        | Revision number from TOH payload.                                                     |
| `ExtraData`       | Any extra keys and values from config overrides.                                      |

Symbiosis places any unrecognized configuration keys from overrides to `ExtraData`.
This is a good place to add new TOH specific keys that do not conform to the two-letter specification of the payload data.

Borrowing i2c-dev compatible character device
---------------------------------------------
In addition to TOH info, the interface provides access to [_i2c-dev compatible character device_](https://www.kernel.org/doc/html/latest/i2c/dev-interface.html) that can be used for controlling TOH from services or apps.
Access is given to the binaries defined in [configuration](configuration.md#access), and always to _root user_.
The access works via borrowing principle, so that only one process can get it at a time.
Borrowing of the access turns on power output to TOH and power on the I²C/I3C bus.

Note that due to use of _I3C wrapper driver_, all target addresses must be listed [in configuration](configuration.md#devices) so that symbiosis can add devices for them and thus they can be used via the character device.

When access is borrowed the process should be prepared to also drop the access when TOH is disconnected (e.g. the aforementioned `InterfacesRemoved` signal is received).
If the service is controlled via _systemd_ by symbiosis, then it will be stopped on TOH disconnect.
It can also return the borrow by calling `ReturnI2cDevAccess` any time, and depending on TOH configuration and previously given arguments on D-Bus this can turn off the power output to TOH.

This functionality is exposed via the following methods:
| Method                        | Description                                                            |
|-------------------------------|------------------------------------------------------------------------|
| `BorrowI2cDevAccess`          | Borrows the character device. Power is toggled as specified in config. |
| `BorrowI2cDevAccessWithPower` | Otherwise as above but power is set as specified by the argument.      |
| `ReturnI2cDevAccess`          | Return the character device access.                                    |

Borrowing methods send back file descriptor that accesses TOH I²C bus directly.
Use `ioctl(fd, I2C_SLAVE, address)` to set the target device address.
Borrowing turns on 5V output on TOH and also powers on the bus enabling pull-ups.

`BorrowI2cDevAccessWithPower` is different from `BorrowI2cDevAccess` only so that it takes a boolean to tell if 5V output should be left on after returning access to the device.
This can useful if one wants to do one-off operation on the bus and leave the TOH powered on.

When access to the character device is lent, no other process can request it from the D-Bus interface.
Access is considered returned when the process that borrowed it disappears from system bus, or it returns the access by calling `ReturnI2cDevAccess`.
The process must stop using the file descriptor when it returns access.

Note that the driver behind the character device is not i2c-dev but only i2c-dev compatible toh_bus driver.
Its functionality is a superset of i2c-dev and it supports the same operations and ioctls.
When TOH is disconnected or borrow ends symbiosis revokes access via existing open file descriptors,
and if service wants to use the device again, it must borrow the character device again.
Earlier versions of symbiosis returned actual i2c-dev character device that could not revoke open file descriptors.

Also note that symbiosis cannot fully control the access via the character device.
It is possible to gain access to the device as root user outside symbiosis and symbiosis cannot control that.
Although it is possible to share the file descriptor to other processes, that is not recommended and those file descriptors are also subject to the same revoking rules.
Well-behaving clients should use the device only through symbiosis and follow the contract above.
Furthermore symbiosis allows access to the device without root user as long as the caller is allowed in configuration.

Subscribing to interrupts
-------------------------
Services may also subscribe to TOH generated interrupts via the same D-Bus object.
Interrupts can be subscribed by any process allowed by [configuration](configuration.md#access), and always by _root user_.
All subscribers will receive the notifications.

This functionality is exposed via the following method:
| Method                | Description                                                                    |
|-----------------------|--------------------------------------------------------------------------------|
| `SubscribeInterrupts` | Returns file descriptor to socket that receives data when an interrupt occurs. |

Calling `SubscribeInterrupts` does not affect TOH power and the subscription does not need to be cancelled by calling a D-Bus method.
The return value is a file descriptor to a socket that receives a single byte on every interrupt that occurs after subscribing.
The caller may close the file descriptor if it no longer wishes to receive interrupt notifications.
If the caller is the service controlling TOH, it should read all the bytes received and clear the interrupt as soon as possible.
Clearing interrupt can be done for example by communicating with TOH over I²C.

TOH generated interrupts are interrupts that happen after TOH has been successfully detected by symbiosis and TOH is raising the interrupt line by pulling INT pin high.
Symbiosis detects this as TOH removal if ID pin voltage is outside the acceptable range.
If symbiosis does not detect TOH removal, it sends an interrupt notification to all subscribed processes.
Subscribed processes are recommended to read all received bytes and discard them before acting on an interrupt.
On detected TOH removal symbiosis closes the sending end of the socket and a socket close should be interpreted as TOH removal.
The socket cannot be used for sending information back to symbiosis.
The file descriptor should be closed when it is not useful any more.

This should not be used for counting interrupts as the number of bytes received does not necessarily represent the number of times the interrupt line was held high.
It also does not notify of any interrupts that happened before subscribing.
Generally TOH should hold interrupt line high only when it wants to inform device side service that there is data to read.
They must not send interrupts until TOH has been detected since that can interfere with TOH detection.
Thus it is recommended that the controlling service will communicate with TOH after subscribing to interrupts clearing any previous interrupts and allowing any future interrupts to occur.

Listing targets
---------------
It is possible to find out what target addresses are exposed on the bus with D-Bus.
All configured devices for I²C and I3C are presented as D-Bus objects under _/org/sailfishos/tohd1/bus_.
This is particularly important for I3C where devices have dynamically assigned target addresses.

I²C devices are presented on _/org/sailfishos/tohd1/bus/i2c/<address>_ paths where _<address>_ is device's target address in four digit hexadecimal format.
I3C devices are presented on _/org/sailfishos/tohd1/bus/i3c/<address>_ paths where _<address>_ is device's dynamic target address in four digit hexadecimal format.
Use `org.freedesktop.DBus.ObjectManager` interface on _/org/sailfishos/tohd1_ to obtain a list of these devices.

### I²C devices
I²C devices have `org.sailfishos.tohd1.I2cDevice` interface that exposes two properties that show the device's target address and given name.
These values come from the configuration.

| Property  | Description             |
|-----------|-------------------------|
| `Address` | Device target address.  |
| `Name`    | Device name for kernel. |

### I3C devices
I3C devices have `org.sailfishos.tohd1.I3cDevice` interface that exposes not only devices dynamic target address but also their provisional ID and BCR and DCR register values.
Those allow determining the device and its address to communicate with.

| Property          | Description                                                                     |
|-------------------|---------------------------------------------------------------------------------|
| `Bcr`             | Bus Characterization Register value.                                            |
| `Dcr`             | Device Characterization Register value.                                         |
| `DynamicAddress`  | Dynamic target address for the device. Use this to communicate with the device. |
| `ProvisionalId`   | Provisional ID of the device.                                                   |
