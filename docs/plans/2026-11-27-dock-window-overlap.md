# Dock window overlap

- Register the Dock as a Windows AppBar on the primary display so maximized windows leave a clear strip for it.
- Use normal window stacking so manually positioned windows can cover the Dock and receive clicks in the shared area.
- Update the reserved area when the display or Windows taskbar changes and release it when the Dock closes.
- Reserve 54 pixels at 100% scaling, including the bottom gap, and keep hover magnification inside that space.
- Verify window input, Dock input, and work area restoration on Windows.
