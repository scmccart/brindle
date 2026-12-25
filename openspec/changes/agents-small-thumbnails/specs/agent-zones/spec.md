# Spec Delta

## ADDED Requirements

### Requirement: A remote's thumbnails travel small
For the thumbnail of an image that an agent on a remote sent, Brindle SHALL read a small picture that the remote's server makes, at most 264 px on its longer edge, and not the image. It SHALL read the image itself when the user opens it or shows it in its folder. An image whose copy is at most 64 KiB SHALL be read whole, as before, and so SHALL every image of an agent on the machine Brindle runs on.

#### Scenario: A screen of photos
- **WHEN** an agent on a remote sends six photos of 3 MiB each and their rows are in view
- **THEN** the six thumbnails show after less than 1 MiB was read from the remote

#### Scenario: Opened
- **WHEN** the user then presses one of the thumbnails
- **THEN** the image view shows how much of that photo has arrived, and then the photo in full

#### Scenario: A small icon
- **WHEN** an agent on a remote sends a PNG of 12 KiB
- **THEN** Brindle reads the PNG, and the server makes nothing

#### Scenario: A local agent
- **WHEN** an agent on the user's own machine sends a photo
- **THEN** Brindle reads the server's copy and scales it, and the server decodes nothing

### Requirement: A small picture looks as the scaled image does
A thumbnail made on a remote SHALL have the pixels that Brindle would have drawn from the whole image: the same size and proportions, the same side up, its transparency kept, and the first frame of an animated image. An image that Brindle can't draw SHALL show the image icon and its name, whichever machine found that out.

#### Scenario: A transparent image
- **WHEN** an agent on a remote sends a PNG with a transparent background
- **THEN** its thumbnail shows the zone's background through it, as a local agent's does

#### Scenario: A photo on its side
- **WHEN** an agent on a remote sends a photo that its camera marked as lying on its side
- **THEN** its thumbnail is the right way up

#### Scenario: Damaged bytes on a remote
- **WHEN** an agent on a remote sends a PNG whose bytes are cut short
- **THEN** its thumbnail is an image icon with its name, and the image isn't read to find that out

### Requirement: Thumbnails without a small picture
When a remote's server can't make small pictures, or couldn't make this one for a reason that isn't the image's, Brindle SHALL read the whole image for the thumbnail, as before. A small picture that isn't what was asked for SHALL show the image icon.

#### Scenario: A server that doesn't make them
- **WHEN** Brindle connects to a remote whose server doesn't say that it makes small pictures
- **THEN** that remote's thumbnails show as before, each from the whole image

#### Scenario: The host can't start one more program
- **WHEN** the server can't start the program that makes a small picture
- **THEN** the thumbnail is made from the whole image, and the server's log says why

#### Scenario: A server that answers with something else
- **WHEN** a remote's server answers with a picture of 4,000 by 4,000 px in place of the small one
- **THEN** the thumbnail is the image icon, and the picture isn't decoded
