// Checks that the structs written by hand in device/usb.rs match libusb.h.
#include <libusb.h>
#include <stddef.h>
#include <sys/time.h>
#define AT(type, field, n) _Static_assert(offsetof(struct type, field) == n, #type "." #field)
#define SIZE(type, n) _Static_assert(sizeof(struct type) == n, #type)
AT(libusb_transfer, callback, 32);
AT(libusb_transfer, user_data, 40);
AT(libusb_transfer, buffer, 48);
AT(libusb_transfer, num_iso_packets, 56);
AT(libusb_transfer, iso_packet_desc, 60);
SIZE(libusb_iso_packet_descriptor, 12);
AT(libusb_endpoint_descriptor, wMaxPacketSize, 4);
SIZE(libusb_endpoint_descriptor, 32);
AT(libusb_interface_descriptor, endpoint, 16);
AT(libusb_interface_descriptor, extra_length, 32);
SIZE(libusb_interface_descriptor, 40);
SIZE(libusb_interface, 16);
AT(libusb_config_descriptor, interface, 16);
AT(libusb_config_descriptor, extra_length, 32);
SIZE(libusb_config_descriptor, 40);
SIZE(timeval, 16);
